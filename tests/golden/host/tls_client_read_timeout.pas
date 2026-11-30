// puy-test: native-only, tls, test-ext, test-net=native
// A timed-out read on an established TLS stream leaves it available for later I/O.
program TlsClientReadTimeout;

uses System.SysUtils, System.Classes, Puy.Net.Tls, Puy.Tasks, TestExt.Tls;

begin
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('echo')));
  Tls.Handshake;
  var Bytes: TBytes;
  SetLength(Bytes, 5);
  Tls.ReadTimeout := 100;
  try
    Tls.Read(Bytes, 5);
  except
    on E: ETimeoutError do WriteLn(E.ClassName);
  end;
  Tls.ReadTimeout := 5000;
  var Hello := TEncoding.UTF8.GetBytes('hello');
  Tls.WriteBuffer(Hello, 5);
  Tls.ReadBuffer(Bytes, 5);
  WriteLn(TEncoding.UTF8.GetString(Bytes));
  Tls.Close;
end.
