program SupervisorInterrupted;

// A deadline that ends Run while Restart is stopping a child that ignores SIGTERM still kills
// that child at once on the way out, instead of leaving it in Stopping. An Inherit child writes
// to the supervisor's own standard output.
uses
  System.SysUtils, System.Diagnostics, Puy.Isolates, Puy.Process, Puy.Tasks;

const
  States: array[TChildState] of string = ('Starting', 'Running', 'Backoff', 'Stopping',
    'Stopped', 'Exited', 'Fatal');

begin
  var Ups := TChannel<Boolean>.Create(1);
  var S := TSupervisor.Create;
  var Passthrough := TSupervisedChild.Create('inherited',
    TCommand.Create('/bin/sh').Args(['-c', 'echo inherited output']));
  Passthrough.Restart := TRestartPolicy.Never;
  Passthrough.Output := TChildOutput.Inherit;
  S.Add(Passthrough);
  // SIG_IGN survives exec: only SIGKILL ends this one
  var Stubborn := TSupervisedChild.Create('stubborn',
    TCommand.Create('/bin/sh').Args(['-c', 'trap '''' TERM; echo up; exec sleep 60']));
  Stubborn.StopTimeout := 60000;
  Stubborn.StartSeconds := 0;
  Stubborn.Output := TChildOutput.Callback;
  Stubborn.OnLine :=
    procedure(ChildName: string; IsStderr: Boolean; Line: string)
    begin
      if Line = 'up' then
        Ups.Send(True);
    end;
  S.Add(Stubborn);
  var Clock := TStopwatch.StartNew;
  try
    TTask.WithTimeout(2000,
      procedure
      begin
        var Restarter := TTask.Future(
          procedure
          begin
            Ups.Receive;
            S.Restart('stubborn');
          end);
        S.Run;
      end);
  except
    on E: ETimeoutError do WriteLn('timed out');
  end;
  var Info := S.Status[1];
  WriteLn(States[Info.State], ' ', Info.LastExit.ToString, ' ', Clock.ElapsedMilliseconds < 10000);
end.
