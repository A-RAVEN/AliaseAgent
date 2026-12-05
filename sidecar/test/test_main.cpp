#define CATCH_CONFIG_RUNNER
#include <catch2/catch_all.hpp>
#include <curl/curl.h>
#ifdef _WIN32
#include <winsock2.h>
#endif

#include "temp_dir.h"

int main(int argc, char* argv[]) {
#ifdef _WIN32
    WSADATA wsa;
    WSAStartup(MAKEWORD(2, 2), &wsa);
#endif
    TempDir run;
    if (run.path().empty()) return 1;
#ifdef _WIN32
    if (!SetEnvironmentVariableW(L"ALIASAGENT_PROFILE", L"test")) return 1;
    if (!SetEnvironmentVariableW(L"ALIASAGENT_DATA_ROOT", test_path_utf8(run.path()).c_str())) return 1;
#else
    if (setenv("ALIASAGENT_PROFILE", "test", 1) != 0) return 1;
    if (setenv("ALIASAGENT_DATA_ROOT", run.path().c_str(), 1) != 0) return 1;
#endif
    curl_global_init(CURL_GLOBAL_ALL);

    int result = Catch::Session().run(argc, argv);

    curl_global_cleanup();
#ifdef _WIN32
    WSACleanup();
#endif
    return result;
}
