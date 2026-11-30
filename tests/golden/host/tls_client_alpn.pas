// puy-test: native-only, tls, test-ext, test-net=native
// ALPN reports the agreed name and validates the UTF-8 length of every offer.
program tls_client_alpn;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

procedure CheckInvalid(const Inner: TStream; const Options: TTlsClientOptions);
begin
  try
    TTlsStream.Create(Inner, Options, False);
  except
    on E: EArgumentException do WriteLn(E.Message);
  end;
end;

begin
  var Options := Default(TTlsClientOptions);
  Options.Alpn := ['http/1.1'];
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('alpn')), Options);
  Tls.Handshake;
  WriteLn(Tls.NegotiatedAlpn);
  Tls.Close;
  Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('alpn')));
  Tls.Handshake;
  WriteLn('[', Tls.NegotiatedAlpn, ']');
  Tls.Close;

  var Inner := TMemoryStream.Create;
  Options.ServerName := 'localhost';
  Options.Alpn := [''];
  CheckInvalid(Inner, Options);
  Options.Alpn := [StringOfChar('é', 128)];
  CheckInvalid(Inner, Options);
  Options.ServerName := '';
  Options.Alpn := nil;
  CheckInvalid(Inner, Options);
end.
