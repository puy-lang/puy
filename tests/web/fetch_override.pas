program FetchOverride;

// THTTPClient over network.fetch (docs/spec/web.md 4.10): check-web gives the case a function of
// the runner (crates/puy-testsuite/web/run.mjs, the section fetch) in place of the host's fetch.
// It gets the Request the glue built (the same headers as fetch: Cookie and User-Agent are left
// out) and answers with the method, the URL, the headers, the redirect mode and the body it got.
// A value that is not a Response and a rejection fail the request.

uses
  System.SysUtils,
  Puy.Net.Http,
  Puy.Net.HttpClient;

procedure Attempt(const Client: THTTPClient; const URL: string);
begin
  try
    var Response := Client.Get(URL);
    WriteLn(URL, ': ', Response.StatusCode);
  except
    on E: Exception do
      WriteLn(URL, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Client := THTTPClient.Create;
  Client.Accept := 'text/plain';
  Client.CustomHeaders['X-Custom'] := 'é';
  var Headers := THttpHeaders.Create;
  Headers.Add('Cookie', 'a=1');
  Headers.Add('User-Agent', 'mine');
  var Response := Client.Post('http://fake.test/post?q=1', 'body of the post', Headers);
  WriteLn(Response.StatusCode, ' ', Response.StatusText, ', X-Fake: ', Response.HeaderValue('X-Fake'));
  Write(Response.ContentAsString);
  Client.HandleRedirects := False;
  Response := Client.Get('http://fake.test/get');
  WriteLn(Response.StatusCode, ' ', Response.StatusText);
  Write(Response.ContentAsString);
  Attempt(Client, 'http://fake.test/not-a-response');
  Attempt(Client, 'http://fake.test/reject');
end.
