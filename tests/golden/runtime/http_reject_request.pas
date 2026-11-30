program http_reject_request;

// Requests check Host, version syntax and the distinction between no input and a truncated head.
uses System.SysUtils, System.Classes, Puy.Net.Http;

const CRLF = #13#10;

procedure Check(const LabelText, Wire: string);
begin
  Write(LabelText, ': ');
  try
    var R := THttpReader.Create(TBytesStream.Create(TEncoding.UTF8.GetBytes(Wire)), THttpLimits.ServerDefault);
    var H := R.ReadRequestHead;
    if H <> nil then
    begin
      var Body := R.OpenRequestBody(H);
      var Bytes: TBytes;
      SetLength(Bytes, 16);
      while Body.Read(Bytes, Length(Bytes)) > 0 do
      begin
      end;
    end;
    WriteLn('ok');
  except
    on E: EHttpProtocolError do WriteLn(E.ClassName, ' ', E.StatusCode, ' ', E.Message);
  end;
end;

begin
  Check('no Host', 'GET / HTTP/1.1' + CRLF + CRLF);
  Check('duplicate Host', 'GET / HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'host: a' + CRLF + CRLF);
  Check('duplicate 1.0', 'GET / HTTP/1.0' + CRLF + 'Host: a' + CRLF + 'host: b' + CRLF + CRLF);
  var VersionList: TArray<string> := ['HTTP/2.0', 'HTTP/0.9', 'HTTP/1.10', 'http/1.1'];
  for var Version in VersionList do
    Check(Version, 'GET / ' + Version + CRLF + CRLF);
  Check('partial line', 'GET / HT');
  Check('partial CRLF', 'GET / HTTP/1.1' + #13);
  Check('partial head', 'GET / HTTP/1.1' + CRLF + 'Host: example.test' + CRLF);
  Check('only leading line', CRLF);
  Check('clean EOF', '');
end.
