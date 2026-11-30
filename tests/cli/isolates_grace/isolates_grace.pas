program IsolatesGrace;

// An isolate still running when the grace period after the end of the main program is over
// (3 s; docs/spec/isolates.md 13.6): the tasks of the main isolate and the isolates left are
// reported, each isolate with where it was started and what its tasks did after it was
// canceled, and the program ends without its finishing stage, its exit code 1. The warning and
// the report name the isolate (docs/spec/isolates.md 12.7).

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

procedure Stuck;
begin
  try
    Sleep(100000);
  finally
    Sleep(100000);
  end;
end;

var
  T: ITask;
  Options: TIsolateOptions;
begin
  Options := Default(TIsolateOptions);
  Options.Name := 'stuck';
  T := TIsolate.Run(procedure begin Stuck end, Options);
  Sleep(50);
  WriteLn('main ends');
end.
