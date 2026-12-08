// puy-test: random=12345, clock=0
program HttpServerRequestId;

// The server generates a fresh lowercase hexadecimal ID unless it trusts a valid first
// X-Request-Id header. Check the character set, the length limits and repeated headers.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.HttpServer;

var
  Id: string;

function RememberId(const Request: THttpServerRequest): THttpServerResponse;
begin
  Id := Request.Id;
  Result := THttpServerResponse.Empty;
end;

procedure Serve(const Server: THttpServer; const Headers: string);
begin
  Id := '';
  var Input := 'GET / HTTP/1.0'#13#10 + Headers + #13#10;
  Server.ServeConnection(TBytesStream.Create(TEncoding.UTF8.GetBytes(Input)),
    Default(TIPEndPoint));
end;

function IsGeneratedId(const Value: string): Boolean;
begin
  if Length(Value) <> 16 then
    Exit(False);
  for var I := 1 to Length(Value) do
    if not (Value[I] in ['0'..'9', 'a'..'f']) then
      Exit(False);
  Result := True;
end;

begin
  var Server := THttpServer.Create(RememberId);
  Serve(Server, '');
  WriteLn('generated: ', IsGeneratedId(Id));
  var First := Id;
  Serve(Server, 'X-Request-Id: from-client'#13#10);
  WriteLn('untrusted header ignored: ', IsGeneratedId(Id));
  WriteLn('next request has a fresh ID: ', Id <> First);

  var Options := THttpServerOptions.Default;
  Options.TrustRequestIdHeader := True;
  Server := THttpServer.Create(RememberId, Options);
  Serve(Server, 'x-rEQuEsT-iD: AxZ-9_.:b'#13#10'X-Request-Id: second'#13#10);
  WriteLn('first valid header: ', Id);
  Serve(Server, 'X-Request-Id: Z'#13#10);
  WriteLn('one byte: ', Id);
  var MaxId := StringOfChar('b', 128);
  Serve(Server, 'X-Request-Id: ' + MaxId + #13#10);
  WriteLn('128 bytes accepted: ', Id = MaxId);
  Serve(Server, 'X-Request-Id: ' + StringOfChar('b', 129) + #13#10);
  WriteLn('129 bytes rejected: ', IsGeneratedId(Id));
  Serve(Server, 'X-Request-Id: with space'#13#10);
  WriteLn('space rejected: ', IsGeneratedId(Id));
  Serve(Server, 'X-Request-Id: é'#13#10);
  WriteLn('non-ASCII rejected: ', IsGeneratedId(Id));
  Serve(Server, 'X-Request-Id:'#13#10'X-Request-Id: valid-later'#13#10);
  WriteLn('empty first header rejected: ', IsGeneratedId(Id));
end.
