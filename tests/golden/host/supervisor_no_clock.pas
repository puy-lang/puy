// puy-test: no-process
program SupervisorNoClock;

// The supervisor measures how long its children run: without the host's clock Run fails before
// it starts anything, and can be run again.
uses
  System.SysUtils, Puy.Process;

begin
  var S := TSupervisor.Create;
  S.Add(TSupervisedChild.Create('a', TCommand.Create('tool')));
  for var I := 1 to 2 do
    try
      S.Run;
    except
      on E: ENotSupportedException do WriteLn(E.ClassName, ': ', E.Message);
    end;
  WriteLn(Ord(S.Status[0].State) = Ord(TChildState.Stopped));
end.
