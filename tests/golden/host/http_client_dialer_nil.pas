// puy-test: test-net, clock=0
program HttpClientDialerNil;

// A dialer that returns nil reports a bad dial for either scheme before the HTTP or TLS layer
// tries to use the missing stream.
uses
  System.SysUtils, Puy.IO, Puy.Net.HttpClient;

type
  TNilDialer = class(TRefObject, IStreamDialer)
    function Dial(Timeout: Integer = -1): TIOStream;
    function Address: string;
  end;

function TNilDialer.Dial(Timeout: Integer): TIOStream;
begin
  Result := nil;
end;

function TNilDialer.Address: string;
begin
  Result := 'test:nil';
end;

begin
  var Client := THTTPClient.Create;
  Client.Dialer := TNilDialer.Create;
  var URLs: TArray<string> := ['http://nil.test/', 'https://nil.test/'];
  for var URL in URLs do
    try
      Client.Get(URL);
    except
      on E: Exception do
        WriteLn(URL, ' ', E.ClassName, ': ', E.Message);
    end;
end.
