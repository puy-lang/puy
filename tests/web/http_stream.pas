program HttpStream;

// The body of OpenStream comes from fetch a piece at a time: the first part is read while the
// server still holds the rest, which it sends only after a second request (so a body read whole
// before returning would never end). Read takes at most Count bytes and keeps the rest, and
// closing a body before its end cancels it.

uses
  System.SysUtils,
  System.Classes,
  Puy.Net.HttpClient;

function Text(const B: TBytes; N: Integer): string;
begin
  Result := TEncoding.UTF8.GetString(Copy(B, 0, N));
end;

begin
  var Base := GetEnvironmentVariable('PUY_TEST_HTTP');
  var Client := THTTPClient.Create;
  var R := Client.OpenStream('GET', Base + '/stream');
  WriteLn(R.StatusCode, ' ', R.ContentStream.CanSeek);
  var Buffer: TBytes;
  SetLength(Buffer, 64);
  var N := R.ContentStream.Read(Buffer, 0, 3);
  WriteLn('[', Text(Buffer, N), ']');
  N := R.ContentStream.Read(Buffer, 0, 64);
  Write('[', Text(Buffer, N), ']');
  WriteLn(Client.Get(Base + '/release').StatusCode);
  N := R.ContentStream.Read(Buffer, 0, 64);
  Write('[', Text(Buffer, N), ']');
  WriteLn(R.ContentStream.Read(Buffer, 0, 64));
  try
    R.ContentStream.Write(Buffer, 0, 1);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  R.ContentStream.Close;
  try
    R.ContentStream.Read(Buffer, 0, 1);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  // A body left before its end
  R := Client.OpenStream('GET', Base + '/slow-body');
  WriteLn(R.ContentStream.Read(Buffer, 0, 64));
  R.ContentStream.Close;
  // Closing the body cancels it: the server sees the response given up
  var Aborted := '';
  for var I := 1 to 100 do
  begin
    Aborted := Client.Get(Base + '/aborted').ContentAsString;
    if Aborted = '1' then
      Break;
    Sleep(10);
  end;
  WriteLn('aborted: ', Aborted);
  WriteLn('done');
end.
