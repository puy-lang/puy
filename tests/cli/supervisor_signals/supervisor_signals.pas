program SupervisorSignals;

// SIGTERM to a supervisor stops its children in reverse order and Run returns. SIGHUP does not
// end it. A child that ignores SIGTERM is killed after its StopTimeout.
uses
  System.SysUtils, Puy.Isolates, Puy.Process, Puy.Tasks;

const
  States: array[TChildState] of string = ('Starting', 'Running', 'Backoff', 'Stopping',
    'Stopped', 'Exited', 'Fatal');

function Child(const Name, Script: string; const Ups: TChannel<Boolean>): TSupervisedChild;
begin
  Result := TSupervisedChild.Create(Name, TCommand.Create('/bin/sh').Args(['-c', Script]));
  Result.StartSeconds := 0;
  Result.Output := TChildOutput.Callback;
  Result.OnLine :=
    procedure(ChildName: string; IsStderr: Boolean; Line: string)
    begin
      // The shell reports the sleep it ran as terminated on its standard error
      if IsStderr then
        Exit;
      if Line = 'up' then
        Ups.Send(True)
      else
        WriteLn(ChildName, ': ', Line);
    end;
end;

begin
  var Ups := TChannel<Boolean>.Create(3);
  var S := TSupervisor.Create;
  // The trap runs between the short sleeps, so each child reports that it is stopping
  var Polite := 'trap ''echo stopping; exit 0'' TERM; echo up; while :; do sleep 0.05; done';
  S.Add(Child('first', Polite, Ups));
  S.Add(Child('second', Polite, Ups));
  // SIG_IGN survives exec: only SIGKILL ends this one
  var Stubborn := Child('stubborn', 'trap '''' TERM; echo up; exec sleep 60', Ups);
  Stubborn.StopTimeout := 200;
  S.Add(Stubborn);
  var Sender := TTask.Future(
    procedure
    begin
      for var I := 1 to 3 do
        Ups.Receive;
      // The shell is a child of puy: $PPID is the supervisor
      TCommand.Create('/bin/sh').Args(['-c', 'kill -HUP $PPID']).Status;
      TTask.Select([TTask.After(100)]);
      WriteLn('after SIGHUP: ', States[S.Status[0].State]);
      TCommand.Create('/bin/sh').Args(['-c', 'kill -TERM $PPID']).Status;
    end);
  S.Run;
  Sender.Wait;
  WriteLn('returned');
  for var Info in S.Status do
    WriteLn(Info.Name, ' ', States[Info.State], ' ', Info.LastExit.ToString);
end.
