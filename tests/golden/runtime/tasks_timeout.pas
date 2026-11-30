// puy-test: clock=0
program TasksTimeout;

// TTask.WithTimeout (docs/spec/tasks.md 5): every wait of the scope raises ETimeoutError once the
// deadline passed, and keeps raising at each wait while the scope is left expired, except in the
// clean-up of the ETimeoutError being unwound (its finally and except blocks and what they call);
// a deadline of an outer scope still raises there. The shortest of nested deadlines wins.

uses
  System.SysUtils, System.TimeSpan, Puy.Tasks;

procedure Pause;
begin
  // Waits normally inside the clean-up of the timeout being unwound
  Sleep(10);
  WriteLn('  paused in the clean-up');
end;

begin
  // The deadline raises at the wait; the finally block waits normally
  try
    TTask.WithTimeout(100,
      procedure
      begin
        try
          Sleep(1000);
          WriteLn('not reached');
        finally
          Pause;
        end;
      end);
  except
    on E: ETimeoutError do
      WriteLn('1: ', E.ClassName, ': ', E.Message);
  end;

  // Swallowed in the scope: the next wait raises again
  try
    TTask.WithTimeout(100,
      procedure
      begin
        try
          Sleep(1000);
        except
          on E: Exception do
          begin
            WriteLn('2: swallowed ', E.ClassName);
            Pause;
          end;
        end;
        TTask.Yield;
        WriteLn('not reached');
      end);
  except
    on E: ETimeoutError do
      WriteLn('2: raised again: ', E.Message);
  end;

  // An outer deadline passing in the clean-up of the inner one raises there
  try
    TTask.WithTimeout(150,
      procedure
      begin
        try
          TTask.WithTimeout(100,
            procedure
            begin
              Sleep(1000);
            end);
        except
          on E: ETimeoutError do
          begin
            WriteLn('3: inner: ', E.Message);
            Sleep(1000);
            WriteLn('not reached');
          end;
        end;
      end);
  except
    on E: ETimeoutError do
      WriteLn('3: outer: ', E.Message);
  end;

  // The shorter of nested deadlines wins
  try
    TTask.WithTimeout(50,
      procedure
      begin
        TTask.WithTimeout(5000,
          procedure
          begin
            Sleep(1000);
          end);
      end);
  except
    on E: ETimeoutError do
      WriteLn('4: ', E.Message);
  end;

  // A limit of 0 has passed at the first wait; no wait, no exception
  try
    TTask.WithTimeout(0,
      procedure
      begin
        WriteLn('5: runs');
        TTask.Yield;
      end);
  except
    on E: ETimeoutError do
      WriteLn('5: ', E.Message);
  end;
  WriteLn('6: ', TTask.WithTimeout<Integer>(100,
    function: Integer
    begin
      Sleep(10);
      Result := 42;
    end));

  // TTimeSpan: below a millisecond the message has the fraction; a negative one is refused
  try
    TTask.WithTimeout(TTimeSpan.FromTicks(2500),
      procedure
      begin
        Sleep(1);
      end);
  except
    on E: ETimeoutError do
      WriteLn('7: ', E.Message);
  end;
  WriteLn('8: ', TTask.WithTimeout<string>(TTimeSpan.FromSeconds(1),
    function: string
    begin
      Result := 'in time';
    end));
  try
    TTask.WithTimeout(TTimeSpan.FromTicks(-1), procedure begin end);
  except
    on E: EArgumentOutOfRangeException do
      WriteLn('9: ', E.ClassName, ': ', E.Message);
  end;
  try
    TTask.WithTimeout(10, nil);
  except
    on E: EArgumentNilException do
      WriteLn('10: ', E.Message);
  end;

  // Left: the scope no longer applies
  Sleep(10);
  WriteLn('11: after the scopes');
  TTask.WithTimeout(100,
    procedure
    begin
      Sleep(1000);
    end);
end.
