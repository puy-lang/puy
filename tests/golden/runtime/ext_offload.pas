// puy-test: native-only, test-ext
program ExtOffload;

// The inline and pooled paths return the same value. The pooled job lets another task run.
uses Puy.Tasks, TestExt.Offload;

begin
  WriteLn('inline: ', OffloadAnswer(0));
  var Other := TTask.Future(
    procedure
    begin
      WriteLn('other task');
    end);
  var Answer := OffloadAnswer(200);
  WriteLn('pooled: ', Answer);
  Other.Wait;
end.
