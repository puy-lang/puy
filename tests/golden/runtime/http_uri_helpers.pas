program http_uri_helpers;

// HttpHostText puts an IPv6 address in brackets, and HttpBasicCredentials makes the Basic
// value (RFC 7617) from the percent-decoded user name and password of a URL in UTF-8, without
// line breaks however long.
uses System.SysUtils, Puy.Net.Http;

begin
  var Hosts: TArray<string> := ['example.test', '127.0.0.1', '::1', 'fe80::1%eth0'];
  for var Host in Hosts do
    WriteLn(HttpHostText(Host));
  var URLs: TArray<string> := ['http://user:p%40ss@a.test/', 'http://user@a.test/', 'http://:pw@a.test/',
    'http://%E3%83%A6%E3%83%BC%E3%82%B6:x@a.test/', 'http://a.test/',
    'http://' + StringOfChar('u', 60) + ':' + StringOfChar('p', 60) + '@a.test/'];
  for var URL in URLs do
    WriteLn(HttpBasicCredentials(TURI.Create(URL)));
end.
