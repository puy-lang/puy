program HttpClientUnits;

// The Delphi units of the HTTP client are E3023 instead of E2500 (docs/design/http.md 2.2): the
// note says where the types are, and the fix rewrites `uses` without naming a unit twice, so
// that the fixed program compiles. The names of those units are not E0700.

uses
  System.SysUtils, system.net.HttpClient, System.Net.URLClient, System.Net.HttpClientComponent;

var
  Client: THTTPClient;
  U: TURI;

begin
  Client := THTTPClient.Create;
  U := TURI.Create('http://example.com/a');
  WriteLn(U.Host);
end.
