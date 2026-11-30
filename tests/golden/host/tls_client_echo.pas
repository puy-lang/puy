// puy-test: native-only, tls, test-ext, test-net=native
// A lazy client handshake negotiates TLS 1.3 and Close sends the TLS alert.
program tls_client_echo;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

begin
  var Port := StartTlsServer('echo');
  var Tls := TTlsStream.Connect('localhost', Word(Port));
  var Hello := TEncoding.UTF8.GetBytes('hello');
  Tls.WriteBuffer(Hello, Length(Hello));
  var Reply: TBytes;
  SetLength(Reply, 5);
  Tls.ReadBuffer(Reply, 5);
  WriteLn(TEncoding.UTF8.GetString(Reply));
  WriteLn(Tls.ProtocolVersion);
  WriteLn(Copy(Tls.CipherSuite, 1, 4) = 'TLS_');
  Tls.WriteTimeout := 5000;
  Tls.Close;
  WriteLn(TlsServerSawCloseNotify(Port));
end.
