import 'dart:convert';
import 'dart:io';

class LocalResourceResponse {
  const LocalResourceResponse(
    this.status,
    this.headers, {
    this.bytes = const [],
    this.sse = false,
  });

  factory LocalResourceResponse.text(
    int status,
    String text, {
    Map<String, String> headers = const {},
  }) => LocalResourceResponse(status, {
    'content-type': 'text/plain; charset=utf-8',
    ...headers,
  }, bytes: utf8.encode(text));

  final int status;
  final Map<String, String> headers;
  final List<int> bytes;
  final bool sse;

  void writeHead(HttpResponse response) {
    response.statusCode = status;
    for (final MapEntry(:key, :value) in headers.entries) {
      response.headers.set(key, value);
    }
  }

  Future<void> writeHttp(HttpResponse response) async {
    writeHead(response);
    if (bytes.isNotEmpty) response.add(bytes);
    await response.close();
  }
}
