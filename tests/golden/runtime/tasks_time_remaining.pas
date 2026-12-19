// puy-test: clock=0
program TasksTimeRemaining;

// TTask.TryGetTimeRemaining (docs/spec/stdlib/Puy.Tasks/README.md 4): the time to the first
// deadline of the running task's scopes, False with none; nested scopes give the shortest, a
// started task inherits its starter's deadline and a detached one does not, a passed deadline
// gives zero without raising.

uses
  System.SysUtils, System.TimeSpan, Puy.Tasks;

procedure Show(const Where: string);
var
  R: TTimeSpan;
begin
  if TTask.TryGetTimeRemaining(R) then
    WriteLn(Where, ': ', R.Ticks div TTimeSpan.TicksPerMillisecond, ' ms (', R.Ticks, ' ticks)')
  else
    WriteLn(Where, ': no deadline (', R.Ticks, ' ticks)');
end;

begin
  Show('outside');
  TTask.WithTimeout(1000,
    procedure
    begin
      Show('in 1000');
      Sleep(250);
      Show('after 250');
      TTask.WithTimeout(5000,
        procedure
        begin
          Show('nested 5000');
        end);
      TTask.WithTimeout(100,
        procedure
        begin
          Show('nested 100');
        end);
      TTask.Future(
        procedure
        begin
          Show('future');
        end).Wait;
      TTask.Detached(
        procedure
        begin
          Show('detached');
        end).Wait;
      TTask.Group(
        procedure(G: TTaskGroup)
        begin
          Show('group');
        end);
    end);
  // A deadline that passed gives zero; the call itself does not raise
  try
    TTask.WithTimeout(10,
      procedure
      begin
        try
          Sleep(50);
        except
          on E: ETimeoutError do
            Show('passed');
        end;
      end);
  except
    on E: ETimeoutError do
      WriteLn('timed out');
  end;
  TTask.WithTimeout(TTimeSpan.Create(1234567),
    procedure
    begin
      Show('timespan');
    end);
  Show('outside again');
end.
