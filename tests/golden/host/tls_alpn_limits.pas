// puy-test: native-only, tls, test-ext, test-net=native
// The encoded ALPN list may take 4096 bytes in all: 16 names of 255 bytes connect, 17 are rejected.
program TlsAlpnLimits;

uses System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Tls, Puy.Tasks, TestExt.Tls;

// Count distinct names of 255 bytes each, so each takes 256 bytes in the encoded list.
function LongNames(Count: Integer): TArray<string>;
begin
  SetLength(Result, Count);
  for var I := 0 to Count - 1 do
    Result[I] := StringOfChar('a', 253) + Format('%.2d', [I]);
end;

function ServerOptions(const Alpn: TArray<string>): TTlsServerOptions;
begin
  Result := Default(TTlsServerOptions);
  Result.CertificatePem := TlsTestCertificatePem('server');
  Result.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  Result.Alpn := Alpn;
end;

procedure CheckServer(const Inner: TStream; const Alpn: TArray<string>);
begin
  try
    var Tls := TTlsStream.CreateServer(Inner, ServerOptions(Alpn), False);
    WriteLn('server accepted');
    Tls.Close;
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure CheckClient(const Inner: TStream; const Alpn: TArray<string>);
begin
  var Options := Default(TTlsClientOptions);
  Options.ServerName := 'localhost';
  Options.Alpn := Alpn;
  try
    var Tls := TTlsStream.Create(Inner, Options, False);
    WriteLn('client accepted');
    Tls.Close;
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

// Both peers offer the full 4096-byte list, so the handshake agrees on the server's first name.
procedure Exchange;
begin
  var Names := LongNames(16);
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Options := ServerOptions(Names);
  var Server := TTask.Future<string>(
    function: string
    begin
      var Tls := TTlsStream.CreateServer(Listener.Accept(5000), Options);
      Tls.ReadTimeout := 5000;
      Tls.Handshake;
      Result := Tls.NegotiatedAlpn;
      Tls.Close;
    end);

  var ClientOptions := Default(TTlsClientOptions);
  ClientOptions.Alpn := Names;
  var Client := TTlsStream.Connect('localhost', Listener.LocalEndPoint.Port, ClientOptions, 5000);
  Client.ReadTimeout := 5000;
  Client.Handshake;
  WriteLn('client ALPN: ', Client.NegotiatedAlpn = Names[0], ' ', Length(Client.NegotiatedAlpn));
  WriteLn('server ALPN: ', Server.Value = Names[0]);
  Client.Close;
  Listener.Close;
end;

begin
  Exchange;

  var Inner := TMemoryStream.Create;
  CheckClient(Inner, LongNames(16));
  CheckClient(Inner, LongNames(17));
  CheckServer(Inner, LongNames(16));
  CheckServer(Inner, LongNames(17));
  // A name out of range is reported before the total length.
  CheckClient(Inner, LongNames(17) + ['']);
  CheckServer(Inner, LongNames(17) + ['']);
  Inner.Close;
end.
