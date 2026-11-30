program SignalsDefaultSecond;

// A second SIGINT ends the process at once, whatever the program still does: the clean-up
// below waits for good (a wait in the handler of EInterrupted does not raise it again).
uses
  System.SysUtils, Puy.Process;

procedure Interrupt;
begin
  TCommand.Create('/bin/sh').Args(['-c', 'kill -INT $PPID']).Status;
end;

begin
  try
    Interrupt;
    Sleep(60000);
  except
    on E: EInterrupted do
    begin
      Interrupt;
      Sleep(60000);
    end;
  end;
end.
