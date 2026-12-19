program HttpGet;

// THTTPClient sends over the browser's fetch (docs/spec/stdlib/Puy.Net.HttpClient/Browser.md):
// the status, the headers and the body of a response, a 4xx returned as a response, and a
// redirect the browser follows. A header value is read as UTF-8, as on the other targets. PUY_TEST_HTTP is the server of the runner.

uses
  System.SysUtils,
  Puy.Net.Http,
  Puy.Net.HttpClient;

begin
  var Base := GetEnvironmentVariable('PUY_TEST_HTTP');
  var Client := THTTPClient.Create;
  var R := Client.Get(Base + '/text');
  WriteLn(R.StatusCode, ' ', R.StatusText);
  WriteLn(R.Version = THttpVersion.Http11);
  WriteLn(R.HeaderValue('X-Test'), ' ', R.HeaderValue('X-Utf8'));
  WriteLn(R.MimeType, ' ', R.ContentCharSet, ' ', R.ContentLength);
  Write(R.ContentAsString);
  R := Client.Get(Base + '/status/404');
  Write(R.StatusCode, ' ', R.ContentAsString);
  R := Client.Get(Base + '/redirect');
  Write(R.StatusCode, ' ', R.ContentAsString);
  R := Client.Head(Base + '/text');
  WriteLn(R.StatusCode, ' ', Length(R.ContentAsBytes));
end.
