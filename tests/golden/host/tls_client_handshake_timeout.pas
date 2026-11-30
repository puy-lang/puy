// puy-test: native-only, tls, test-ext, test-net=native
// The handshake deadline abandons the stream, preserving ETimeoutError.
program tls_client_handshake_timeout;

uses System.SysUtils, System.Classes, Puy.Net.Tls, Puy.Tasks, TestExt.Tls;

begin
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('silent')));
  Tls.ReadTimeout := 200;
  try
    Tls.Handshake;
  except
    on E: ETimeoutError do WriteLn(E.ClassName);
  end;
  var Bytes: TBytes;
  SetLength(Bytes, 1);
  try
    WriteLn(Tls.Read(Bytes, 1));
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
  Tls.Close;
end.
