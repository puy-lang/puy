// puy-test: no-net
program UnixNoNet;

uses
  System.SysUtils, Puy.Net.Sockets;

begin
  // Withholding the network rejects connecting and listening.
  try
    TUnixClient.Connect('listener.sock');
  except
    on E: ENotSupportedException do WriteLn('connect ', E.ErrorKind, ': ', E.Message);
  end;
  try
    TUnixListener.Listen('listener.sock');
  except
    on E: ENotSupportedException do WriteLn('listen ', E.ErrorKind, ': ', E.Message);
  end;
end.
