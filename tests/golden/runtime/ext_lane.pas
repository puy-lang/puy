// puy-test: native-only, test-ext
program ExtLane;

// The jobs of a lane run on one thread of its own, also when the isolate has no other task;
// while a job runs there, another task runs.
uses Puy.Tasks, TestExt.Offload;

begin
  WriteLn('alone: ', LaneThreads(0));
  var Other := TTask.Future(
    procedure
    begin
      WriteLn('other task');
    end);
  WriteLn('with a task: ', LaneThreads(200));
  Other.Wait;
end.
