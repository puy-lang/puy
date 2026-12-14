program Main;

// A value of PUY_PASSED_LISTENERS that names no listening TCP socket, or is not a list of
// handle numbers, makes the first TTcpListener.PassedListeners raise ESocketError (ekOther);
// later calls return none (docs/spec/stdlib/Puy.Net.Sockets/README.md 5.7).

uses
  Puy.Net.Sockets,
  System.SysUtils;

begin
  try
    TTcpListener.PassedListeners;
  except
    on E: ESocketError do
      WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  WriteLn('again: ', Length(TTcpListener.PassedListeners));
end.
