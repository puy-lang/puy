program SignalsDefaultGrace;

// A task that does not end within the grace period after SIGINT (PUY_SHUTDOWN_GRACE, 200 ms)
// is reported, and the program ends by SIGINT without its finishing stage.
uses
  System.SysUtils, Puy.Process, Puy.Tasks;

procedure Stuck;
begin
  try
    Sleep(100000);
  finally
    Sleep(100000);
  end;
end;

begin
  TTask.Detached(procedure begin Stuck end);
  WriteLn('before');
  TCommand.Create('/bin/sh').Args(['-c', 'kill -INT $PPID']).Status;
  Sleep(60000);
end.
