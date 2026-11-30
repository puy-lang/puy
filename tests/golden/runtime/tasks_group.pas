// puy-test: clock=0
program TasksGroup;

// TTask.Group (docs/spec/tasks.md 6.1): it returns once the body and every child have finished.
// A child that fails cancels the others and the body; the first failure is raised with the others
// in its Suppressed, the ECanceledError of the group's own cancellation left out. G.Cancel
// cancels the children and the body, G.Future after the group is refused, and a cycle through the
// children at the end of the group is a failure of the group, which still waits for them.

uses
  System.SysUtils, Puy.Tasks;

var
  T: ITask;

begin
  // Every child has finished when the group returns, even those the body never waited for
  var Total := TTask.Group<Integer>(
    function(G: TTaskGroup): Integer
    begin
      var A := G.Future<Integer>(function: Integer begin Sleep(20); Result := 1 end);
      var B := G.Future<Integer>(function: Integer begin Result := 2 end);
      G.Future(procedure begin Sleep(50); WriteLn('unwaited child done') end);
      Result := A.Value + B.Value;
    end);
  WriteLn('total ', Total);

  // A failure cancels the rest; the failures come in the order they happened
  try
    TTask.Group(
      procedure(G: TTaskGroup)
      begin
        G.Future(
          procedure
          begin
            try
              Sleep(1000);
            finally
              WriteLn('slow child canceled');
            end;
          end);
        G.Future(procedure begin Sleep(10); raise EConvertError.Create('never raised') end);
        G.Future(procedure begin raise EInvalidOperation.Create('first') end);
        G.Future(
          procedure
          begin
            try
              Sleep(1000);
            except
              on E: ECanceledError do
                raise EArgumentException.Create('third');
            end;
          end);
        try
          Sleep(1000);
        except
          on E: ECanceledError do
            WriteLn('body canceled');
        end;
      end);
  except
    on E: Exception do
    begin
      WriteLn(E.ClassName, ': ', E.Message);
      for var S in E.Suppressed do
        WriteLn('  suppressed ', S.ClassName, ': ', S.Message);
    end;
  end;

  // The body's own failure
  try
    TTask.Group(
      procedure(G: TTaskGroup)
      begin
        G.Future(procedure begin Sleep(1000) end);
        raise EArgumentException.Create('body fails');
      end);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message, ', suppressed ', Length(E.Suppressed));
  end;

  // G.Cancel: the body's ECanceledError comes out of the group
  var Kept: TTaskGroup := nil;
  try
    TTask.Group(
      procedure(G: TTaskGroup)
      begin
        Kept := G;
        G.Future(procedure begin Sleep(1000) end);
        G.Cancel;
        Sleep(1000);
      end);
  except
    on E: ECanceledError do
      WriteLn('canceled: ', E.Message);
  end;
  try
    Kept.Future(procedure begin end);
  except
    on E: EInvalidOperation do
      WriteLn(E.Message);
  end;

  // A deadline inside the body applies to the children started there
  try
    TTask.Group(
      procedure(G: TTaskGroup)
      begin
        TTask.WithTimeout(30,
          procedure
          begin
            G.Future(procedure begin Sleep(1000) end);
          end);
      end);
  except
    on E: ETimeoutError do
      WriteLn('child timed out: ', E.Message);
  end;

  // A child waiting for the task of its group closes a cycle at the end of the group
  T := TTask.Future(
    procedure
    begin
      TTask.Group(
        procedure(G: TTaskGroup)
        begin
          G.Future(
            procedure
            begin
              try
                T.Wait;
              except
                on E: ECanceledError do
                  WriteLn('child canceled');
              end;
            end);
          TTask.Yield;
        end);
    end);
  try
    T.Wait;
  except
    on E: EDeadlockError do
      WriteLn('group: ', E.Message);
  end;

  try
    TTask.Group(nil);
  except
    on E: EArgumentNilException do
      WriteLn(E.Message);
  end;
end.
