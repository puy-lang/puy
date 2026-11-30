// puy-test: native-only, tls, test-ext, test-net=native
// Certificate failures keep their reason, diagnostic message and inherited error kind.
program tls_client_verify_errors;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

procedure CheckFailure(const Mode: string);
begin
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer(Mode)));
  var Data: TBytes;
  SetLength(Data, 1);
  try
    WriteLn(Tls.Read(Data, 1));
  except
    on E: ETlsError do
    begin
      WriteLn(E.Reason, ': ', E.Message);
      WriteLn(E.ErrorKind);
    end;
  end;
  try
    WriteLn(Tls.Write(Data, 1));
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
  Tls.Close;
end;

begin
  CheckFailure('expired');
  CheckFailure('not-yet-valid');
  CheckFailure('wrong-name');
  CheckFailure('untrusted');
end.
