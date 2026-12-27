#ifndef MOCK_SERVER_H
#define MOCK_SERVER_H

#include <string>
#include <map>
#include <vector>
#include <thread>
#include <mutex>
#include <future>
#include <chrono>
#include <fstream>
#include <sstream>
#include <cstring>
#include <stdexcept>
#include <algorithm>

#ifdef _WIN32
#include <winsock2.h>
#pragma comment(lib, "ws2_32.lib")
#else
#include <sys/socket.h>
#include <netinet/in.h>
#include <unistd.h>
#include <arpa/inet.h>
#endif

// ---------------------------------------------------------------------------
// MockServer — embedded TCP server for testing ModelGateway end-to-end
//
// Runs on a separate std::thread because curl_easy_perform blocks the test
// thread.  Listens on a random port (bind to 0), replays a fixture file as
// a complete HTTP SSE response, and records the incoming HTTP request for
// later inspection by the test.
// ---------------------------------------------------------------------------

class MockServer {
public:
    MockServer() = default;

    ~MockServer() {
        stop();
        if (thread_.joinable()) thread_.join();
    }

    // ---- configuration (task 9.0) ------------------------------------------

    /// Set the Content-Type header for responses (default: text/event-stream).
    void set_content_type(const std::string& ct) { content_type_ = ct; }

    /// Enable plain (non-chunked) response body mode for JSON / web_fetch tests.
    void set_plain_mode(bool v) { plain_mode_ = v; }

    /// Enable multi-request loop mode — serves multiple connections sequentially.
    void set_multi_request(bool v) { multi_request_ = v; }

    /// Set an inline response body (no fixture file needed).
    /// When set, the server uses this string as the response body instead of
    /// reading a fixture file.
    void set_response_body(const std::string& body) { response_body_ = body; }

    /// Enable streaming-with-delay mode: the response body is sent in pieces
    /// of up to chunk_bytes, sleeping chunk_delay_ms between pieces. Used to
    /// verify that callbacks fire in real-time (before curl completes).
    void set_streaming_chunks(size_t chunk_bytes, int chunk_delay_ms) {
        streaming_chunk_bytes_ = chunk_bytes;
        streaming_delay_ms_ = chunk_delay_ms;
    }

    /// Queue a response for multi-request mode (task 9.0d).
    /// Responses are served in FIFO order. When the queue is exhausted,
    /// the last queued response is repeated.
    struct QueuedResponse {
        int status = 200;
        std::string content_type = "text/event-stream";
        std::string body;
        std::map<std::string, std::string> extra_headers;
    };

    void queue_response(int status, const std::string& content_type,
                        const std::string& body,
                        const std::map<std::string, std::string>& extra_headers = {}) {
        QueuedResponse qr;
        qr.status = status;
        qr.content_type = content_type;
        qr.body = body;
        qr.extra_headers = extra_headers;
        response_queue_.push_back(std::move(qr));
    }

    /// Number of HTTP requests served so far (task 9.0d).
    int request_count() const {
        std::lock_guard<std::mutex> lock(mutex_);
        return request_count_;
    }

    // ---- lifecycle ----------------------------------------------------------

    /// Start the server thread.  Binds to a random port, then blocks inside
    /// the thread waiting for connections.
    void start(const std::string& fixture_path, int http_status = 200) {
        fixture_path_ = fixture_path;
        http_status_ = http_status;
        thread_ = std::thread(&MockServer::serve, this);
    }

    /// Block until the server is listening (bind+listen complete).
    /// Throws std::runtime_error on timeout.
    void wait_ready(std::chrono::seconds timeout = std::chrono::seconds(2)) {
        auto f = ready_.get_future();
        if (f.wait_for(timeout) != std::future_status::ready) {
            throw std::runtime_error("MockServer failed to become ready within timeout");
        }
        port_ = f.get();  // propagate any exception from the promise
    }

    /// Return the base URL that ModelGateway should target.
    std::string base_url() const {
        return "http://localhost:" + std::to_string(port_);
    }

    /// Signal the server to stop (for multi-request mode).
    /// Closes the listening socket to interrupt any blocking accept() call.
    void stop() {
        stop_ = true;
#ifdef _WIN32
        if (listen_sock_ != INVALID_SOCKET) {
            closesocket(listen_sock_);
            listen_sock_ = INVALID_SOCKET;
        }
#else
        if (listen_sock_ >= 0) {
            close(listen_sock_);
            listen_sock_ = -1;
        }
#endif
    }

    /// Block until the server thread exits (after handling one connection).
    void join() {
        if (thread_.joinable()) thread_.join();
    }

    // ---- request inspection ------------------------------------------------

    std::string last_method() const {
        std::lock_guard<std::mutex> lock(mutex_);
        return last_method_;
    }

    std::string last_path() const {
        std::lock_guard<std::mutex> lock(mutex_);
        return last_path_;
    }

    std::string last_header(const std::string& name) const {
        std::lock_guard<std::mutex> lock(mutex_);
        // Case-insensitive lookup
        for (const auto& kv : last_headers_) {
            if (iequals(kv.first, name)) return kv.second;
        }
        return "";
    }

    std::string last_body() const {
        std::lock_guard<std::mutex> lock(mutex_);
        return last_body_;
    }

private:
    // ---- server thread ------------------------------------------------------

    void serve() {
#ifdef _WIN32
        SOCKET sock = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
#else
        int sock = socket(AF_INET, SOCK_STREAM, 0);
#endif
        if (sock < 0) {
            ready_.set_exception(std::make_exception_ptr(
                std::runtime_error("socket() failed")));
            return;
        }
        listen_sock_ = sock;  // allow stop() to interrupt accept()

        int opt = 1;
#ifdef _WIN32
        setsockopt(sock, SOL_SOCKET, SO_REUSEADDR, (const char*)&opt, sizeof(opt));
#else
        setsockopt(sock, SOL_SOCKET, SO_REUSEADDR, &opt, sizeof(opt));
#endif

        sockaddr_in addr{};
        addr.sin_family = AF_INET;
        addr.sin_addr.s_addr = inet_addr("127.0.0.1");
        addr.sin_port = 0;  // OS picks a random port

        if (bind(sock, (sockaddr*)&addr, sizeof(addr)) < 0) {
#ifdef _WIN32
            closesocket(sock);
#else
            close(sock);
#endif
            listen_sock_ = INVALID_SOCKET;
            ready_.set_exception(std::make_exception_ptr(
                std::runtime_error("bind() failed")));
            return;
        }

        // Read back the assigned port
#ifdef _WIN32
        int addr_len = sizeof(addr);
#else
        socklen_t addr_len = sizeof(addr);
#endif
        getsockname(sock, (sockaddr*)&addr, &addr_len);
        uint16_t assigned_port = ntohs(addr.sin_port);

        if (listen(sock, 1) < 0) {
#ifdef _WIN32
            closesocket(sock);
#else
            close(sock);
#endif
            listen_sock_ = INVALID_SOCKET;
            ready_.set_exception(std::make_exception_ptr(
                std::runtime_error("listen() failed")));
            return;
        }

        // Signal the test thread — server is ready
        ready_.set_value(assigned_port);

        // Accept connections — single or multi-request loop (task 9.0)
        do {
#ifdef _WIN32
          SOCKET client = accept(sock, nullptr, nullptr);
#else
          int client = accept(sock, nullptr, nullptr);
#endif
          if (client < 0) break;

          // Read the HTTP request
          std::string request = read_http_request(client);
          parse_request(request);

          // Build and send HTTP response
          std::string response = build_response();
          if (streaming_chunk_bytes_ > 0) {
            // Streaming-with-delay mode: send in pieces to exercise real-time
            // callback delivery (callbacks must fire before curl completes)
            size_t pos = 0;
            while (pos < response.size()) {
              size_t n = std::min(streaming_chunk_bytes_, response.size() - pos);
#ifdef _WIN32
              send(client, response.c_str() + pos, (int)n, 0);
#else
              send(client, response.c_str() + pos, n, 0);
#endif
              pos += n;
              if (pos < response.size() && streaming_delay_ms_ > 0) {
                std::this_thread::sleep_for(std::chrono::milliseconds(streaming_delay_ms_));
              }
            }
          } else {
            size_t pos = 0;
            while (pos < response.size()) {
              const size_t rem = response.size() - pos;
#ifdef _WIN32
              const int sent = send(client, response.c_str() + pos,
                                    static_cast<int>(std::min<size_t>(rem, 65536)), 0);
#else
              const ssize_t sent = send(client, response.c_str() + pos, rem, 0);
#endif
              if (sent <= 0) break;
              pos += static_cast<size_t>(sent);
            }
          }
#ifdef _WIN32
          closesocket(client);
#else
          close(client);
#endif
        } while (multi_request_ && !stop_);

#ifdef _WIN32
        closesocket(sock);
#else
        close(sock);
#endif
        listen_sock_ = INVALID_SOCKET;  // prevent stop() from double-closing
    }

    // ---- HTTP helpers -------------------------------------------------------

    std::string read_http_request(
#ifdef _WIN32
        SOCKET client
#else
        int client
#endif
    ) {
        std::string data;
        char buf[4096];
        // Read until we've got the full headers + body
        // Simple approach: keep reading until Content-Length bytes received
        // or socket closes
        while (true) {
#ifdef _WIN32
            int n = recv(client, buf, sizeof(buf), 0);
#else
            ssize_t n = recv(client, buf, sizeof(buf), 0);
#endif
            if (n <= 0) break;
            data.append(buf, n);
            // Stop once we have headers and body (double CRLF + Content-Length)
            size_t hdr_end = data.find("\r\n\r\n");
            if (hdr_end != std::string::npos) {
                // Try to find Content-Length
                std::string headers = data.substr(0, hdr_end);
                size_t cl_pos = headers.find("Content-Length:");
                if (cl_pos == std::string::npos) {
                    cl_pos = headers.find("content-length:");
                }
                if (cl_pos != std::string::npos) {
                    size_t val_start = headers.find(":", cl_pos) + 1;
                    while (val_start < headers.size() &&
                           (headers[val_start] == ' ' || headers[val_start] == '\t'))
                        val_start++;
                    size_t val_end = headers.find("\r\n", cl_pos);
                    std::string cl_str = headers.substr(val_start, val_end - val_start);
                    long content_len = std::stol(cl_str);
                    if ((long)(data.size() - hdr_end - 4) >= content_len) break;
                } else {
                    // No Content-Length — assume headers only (GET) or wait for close
                    if (data.find("POST") == 0 || data.find("PUT") == 0 || data.find("PATCH") == 0) {
                        // POST without Content-Length — read until close
                        continue;
                    }
                    break;
                }
            }
        }
        return data;
    }

    void parse_request(const std::string& raw) {
        std::lock_guard<std::mutex> lock(mutex_);

        // Parse request line: METHOD PATH HTTP/1.1\r\n
        size_t line_end = raw.find("\r\n");
        if (line_end == std::string::npos) return;
        std::string req_line = raw.substr(0, line_end);

        size_t sp1 = req_line.find(' ');
        if (sp1 == std::string::npos) return;
        size_t sp2 = req_line.find(' ', sp1 + 1);
        if (sp2 == std::string::npos) sp2 = req_line.size();

        last_method_ = req_line.substr(0, sp1);
        last_path_ = req_line.substr(sp1 + 1, sp2 - sp1 - 1);

        // Parse headers
        last_headers_.clear();
        size_t pos = line_end + 2;
        while (pos < raw.size()) {
            size_t hdr_end = raw.find("\r\n", pos);
            if (hdr_end == std::string::npos || hdr_end == pos) break;  // empty line = end
            std::string hdr_line = raw.substr(pos, hdr_end - pos);
            size_t colon = hdr_line.find(':');
            if (colon != std::string::npos) {
                std::string key = hdr_line.substr(0, colon);
                std::string val = hdr_line.substr(colon + 1);
                // Trim leading whitespace
                while (!val.empty() && (val[0] == ' ' || val[0] == '\t')) val.erase(0, 1);
                last_headers_[key] = val;
            }
            pos = hdr_end + 2;
        }

        // Parse body (after double CRLF)
        size_t body_start = raw.find("\r\n\r\n");
        if (body_start != std::string::npos) {
            last_body_ = raw.substr(body_start + 4);
        }
    }

    std::string build_response() {
        // Determine response parameters: use queue if available, else fall back
        // to fixture / inline body
        int resp_status = http_status_;
        std::string resp_content_type = content_type_;
        std::string body;
        std::map<std::string, std::string> extra_headers;

        {
            std::lock_guard<std::mutex> lock(mutex_);
            request_count_++;
            size_t idx = request_count_ - 1;
            if (idx < response_queue_.size()) {
                auto& qr = response_queue_[idx];
                resp_status = qr.status;
                resp_content_type = qr.content_type;
                body = qr.body;
                extra_headers = qr.extra_headers;
            }
        }

        // Fall back to fixture / inline body if queue didn't supply one
        if (body.empty() && !response_queue_.empty()) {
            // Queue exhausted but body still empty — use last queued
            auto& last = response_queue_.back();
            resp_status = last.status;
            resp_content_type = last.content_type;
            body = last.body;
            extra_headers = last.extra_headers;
        }

        if (body.empty()) {
            if (!response_body_.empty()) {
                body = response_body_;
            } else {
                std::ifstream f(fixture_path_, std::ios::binary);
                std::ostringstream ss;
                ss << f.rdbuf();
                body = ss.str();
            }
        }

        std::ostringstream resp;
        resp << "HTTP/1.1 " << resp_status << " ";
        if (resp_status == 400) resp << "Bad Request";
        else if (resp_status == 401) resp << "Unauthorized";
        else if (resp_status == 403) resp << "Forbidden";
        else if (resp_status == 429) resp << "Too Many Requests";
        else if (resp_status == 500) resp << "Internal Server Error";
        else resp << "OK";
        resp << "\r\n";
        resp << "Content-Type: " << resp_content_type << "\r\n";
        resp << "Content-Length: " << body.size() << "\r\n";

        // Extra headers (e.g., Retry-After for 429 tests)
        for (auto& kv : extra_headers) {
            resp << kv.first << ": " << kv.second << "\r\n";
        }

        if (!plain_mode_) {
            resp << "Transfer-Encoding: chunked\r\n";
        }
        resp << "\r\n";

        if (plain_mode_) {
            resp << body;
        } else {
            // Chunked encoding
            resp << std::hex << body.size() << std::dec << "\r\n";
            resp << body << "\r\n";
            resp << "0\r\n\r\n";
        }

        return resp.str();
    }

    // ---- utility ------------------------------------------------------------

    static bool iequals(const std::string& a, const std::string& b) {
        if (a.size() != b.size()) return false;
        for (size_t i = 0; i < a.size(); ++i) {
            if (std::tolower((unsigned char)a[i]) != std::tolower((unsigned char)b[i]))
                return false;
        }
        return true;
    }

    std::thread thread_;
    std::promise<uint16_t> ready_;
    uint16_t port_ = 0;
    std::string fixture_path_;
    int http_status_ = 200;

    // Enhanced configuration (task 9.0)
    std::string content_type_ = "text/event-stream";
    bool plain_mode_ = false;
    bool multi_request_ = false;
    bool stop_ = false;
    std::string response_body_;

    // Streaming-with-delay mode (realtime callback tests)
    size_t streaming_chunk_bytes_ = 0;
    int streaming_delay_ms_ = 0;

    // Multi-request response queue (task 9.0d)
    std::vector<QueuedResponse> response_queue_;
    int request_count_ = 0;

    mutable std::mutex mutex_;
    std::string last_method_;
    std::string last_path_;
    std::map<std::string, std::string> last_headers_;
    std::string last_body_;

#ifdef _WIN32
    SOCKET listen_sock_ = INVALID_SOCKET;
#else
    int listen_sock_ = -1;
#endif
};

#endif // MOCK_SERVER_H
