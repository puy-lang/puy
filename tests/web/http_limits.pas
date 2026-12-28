program HttpLimits;

// In the browser THTTPClient keeps its own limits and timeouts: MaxBodySize (by Content-Length
// before reading, else as the body is read), ConnectionTimeout until the head arrives and
// ResponseTimeout for each read of the body (ETimeoutError), and a request given up aborts
// fetch, which the server sees. A failure of fetch or of reading the body is
// ENetHTTPClientException, and a body that failed is not read on as if it had ended.

uses
  System.SysUtils,
  Puy.Net.Http,
  Puy.Net.HttpClient,
  Puy.Tasks;

begin
  var Base := GetEnvironmentVariable('PUY_TEST_HTTP');
  var Client := THTTPClient.Create;
  var Limits := THttpLimits.ClientDefault;
  Limits.MaxBodySize := 10;
  Client.Limits := Limits;
  var Paths: TArray<string> := ['/big', '/big-chunked', '/text'];
  for var Path in Paths do
    try
      WriteLn(Path, ': ', Client.Get(Base + Path).StatusCode);
    except
      on E: Exception do
        WriteLn(Path, ': ', E.ClassName, ': ', E.Message);
    end;
  // A response without a body keeps its Content-Length unchecked
  WriteLn('head: ', Client.Head(Base + '/big').StatusCode);
  Client := THTTPClient.Create;
  Client.ConnectionTimeout := 50;
  try
    Client.Get(Base + '/hang');
  except
    on E: Exception do
      WriteLn('connection timeout: ', E.ClassName);
  end;
  Client.ConnectionTimeout := -1;
  try
    TTask.WithTimeout(50,
      procedure
      begin
        Client.Get(Base + '/hang');
      end);
  except
    on E: Exception do
      WriteLn('task timeout: ', E.ClassName);
  end;
  // The server sees both requests aborted
  var Aborted := '';
  for var I := 1 to 100 do
  begin
    Aborted := Client.Get(Base + '/aborted').ContentAsString;
    if Aborted = '2' then
      Break;
    Sleep(10);
  end;
  WriteLn('aborted: ', Aborted);
  Client.ResponseTimeout := 50;
  var R := Client.OpenStream('GET', Base + '/slow-body');
  var Buffer: TBytes;
  SetLength(Buffer, 8);
  WriteLn(R.ContentStream.Read(Buffer, 0, 8));
  try
    R.ContentStream.Read(Buffer, 0, 8);
  except
    on E: Exception do
      WriteLn('response timeout: ', E.ClassName);
  end;
  // A body cut short by a failure does not end like a whole one
  try
    R.ContentStream.Read(Buffer, 0, 8);
  except
    on E: Exception do
      WriteLn('after the timeout: ', E.ClassName, ': ', E.Message);
  end;
  // A read the caller gives up (TTask.WithTimeout) fails the body the same way
  R := Client.OpenStream('GET', Base + '/slow-body');
  WriteLn(R.ContentStream.Read(Buffer, 0, 8));
  try
    TTask.WithTimeout(50,
      procedure
      begin
        R.ContentStream.Read(Buffer, 0, 8);
      end);
  except
    on E: Exception do
      WriteLn('read given up: ', E.ClassName);
  end;
  try
    R.ContentStream.Read(Buffer, 0, 8);
  except
    on E: Exception do
      WriteLn('after giving up: ', E.ClassName, ': ', E.Message);
  end;
  // The server cuts the connection some time after the head: that must not race with the timeout
  Client.ResponseTimeout := -1;
  R := Client.OpenStream('GET', Base + '/broken');
  WriteLn(R.ContentStream.Read(Buffer, 0, 8));
  try
    R.ContentStream.Read(Buffer, 0, 8);
  except
    on E: ENetHTTPClientException do
      WriteLn('broken: ', E.ClassName, ' ', Pos('cannot read the body of the response: ', E.Message) = 1);
  end;
  try
    Client.Get('http://127.0.0.1:1/');
  except
    on E: ENetHTTPClientException do
      WriteLn('refused: ', E.ClassName, ' ', Pos('the request to `http://127.0.0.1:1/` failed: ', E.Message) = 1, ' ', Pos('CORS', E.Message) > 0);
  end;
end.
