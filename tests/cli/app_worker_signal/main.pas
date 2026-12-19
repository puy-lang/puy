program Main;

// TAppWorker.ExitCode of a worker ended by a signal is 128 plus the signal number, as a shell
// reports it (docs/spec/stdlib/Puy.Workers/README.md): Terminate kills the worker (SIGKILL).

uses
  Puy.IO.Channels,
  Puy.Workers,
  System.Classes,
  System.SysUtils;

begin
  if TAppWorker.Role = 'sleeper' then
  begin
    // Waits for a value that never comes.
    var Values := TRemoteChannel<Integer>.Create(TAppWorker.Parent);
    Values.Send(1);
    Values.Receive;
    Exit;
  end;
  var Sleeper := TAppWorker.Start('sleeper');
  var Values := TRemoteChannel<Integer>.Create(Sleeper.Connection);
  WriteLn('connected ', Values.Receive);
  Sleeper.Terminate;
  Sleeper.Wait;
  WriteLn('exit code ', Sleeper.ExitCode);
  // Once the worker ended, the connection ends too: as a message stream cut short, or as a
  // broken pipe, depending on when the end is seen.
  try
    Values.Receive;
  except
    on EStreamError do
      WriteLn('connection ended');
    on EInOutError do
      WriteLn('connection ended');
  end;
end.
