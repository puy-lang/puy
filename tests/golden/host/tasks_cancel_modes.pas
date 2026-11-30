// puy-test: test-ext, clock=0
program TasksCancelModes;

// What a deadline does to a call of an extension that is not done (docs/spec/tasks.md 5.4):
// `drop` drops its future and raises at once, `detach` moves it to the abandoned calls (its token
// set) and raises at once, `complete` waits for it to finish and then raises, unless the scope
// abandons blocking operations: then it is abandoned as `detach`. An abandoned call goes on
// behind, polled when it wakes, and is dropped once done.

uses
  System.SysUtils, Puy.Tasks, Puy.Runtime, TestExt;

procedure Run(const Name: string; const Proc: TProc; Options: TTimeoutOptions = []);
begin
  try
    TTask.WithTimeout(100, Proc, Options);
    WriteLn(Name, ': no exception');
  except
    on E: ETimeoutError do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
  WriteLn('  ', PollsReport, '; abandoned now ', TTaskStats.AbandonedOperations);
end;

begin
  Run('drop',
    procedure
    begin
      WriteLn('  got ', WaitPolls(1000000, ''));
    end);
  Run('detach',
    procedure
    begin
      WriteLn('  got ', WaitPollsDetached(2));
    end);
  Sleep(10);
  WriteLn('after a wait: ', PollsReport, '; abandoned now ', TTaskStats.AbandonedOperations);
  Run('complete',
    procedure
    begin
      WriteLn('  got ', WaitPollsComplete(3, False));
    end);
  Run('complete, abandoned',
    procedure
    begin
      WriteLn('  got ', WaitPollsComplete(2, False));
    end, [TTimeoutOption.AbandonBlocking]);
  Sleep(10);
  WriteLn('after a wait: ', PollsReport, '; abandoned now ', TTaskStats.AbandonedOperations);
  Run('done in time',
    procedure
    begin
      WriteLn('  got ', WaitPollsComplete(3, True));
    end);
end.
