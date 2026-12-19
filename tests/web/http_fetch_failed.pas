program HttpFetchFailed;

// The default fetch keeps the CORS note at the end. The host supplies the reason.
uses
  System.SysUtils,
  Puy.Net.HttpClient;

const
  Prefix = 'the request to `http://127.0.0.1:1/` failed: ';
  Note = ' (the browser does not say why: the network, or a response that CORS does not allow)';

begin
  var Client := THTTPClient.Create;
  try
    Client.Get('http://127.0.0.1:1/');
  except
    on E: Exception do
    begin
      WriteLn('class: ', E.ClassName = 'ENetHTTPClientException');
      WriteLn('prefix: ', Pos(Prefix, E.Message) = 1);
      WriteLn('suffix: ', Copy(E.Message, Length(E.Message) - Length(Note) + 1, Length(Note)) = Note);
      WriteLn('reason: ', Length(E.Message) > Length(Prefix) + Length(Note));
    end;
  end;
end.
