// puy-test: clock=0
program TasksCancel;

// ITask.Cancel and TTask.CheckCanceled (docs/spec/tasks.md 5.2, 5.3): a canceled task raises
// ECanceledError where it waits (woken if it waits already, at its next wait otherwise) and its
// status is Canceled. The tasks started from it with TTask.Future are canceled with it; those
// started with TTask.Detached are not. Canceling a task that finished does nothing.

uses
  System.SysUtils, Puy.Tasks;

const
  Names: array[TTaskStatus] of string = ('Running', 'Completed', 'Failed', 'Canceled');

begin
  // Canceled while it waits: woken, its finally block runs
  var A := TTask.Future(
    procedure
    begin
      try
        Sleep(10000);
      finally
        WriteLn('a: finally');
      end;
    end);
  TTask.Yield;
  A.Cancel;
  WriteLn('a: ', Names[A.Status], ' before it runs');
  try
    A.Wait;
  except
    on E: ECanceledError do
    begin
      WriteLn('a: ', E.ClassName, ': ', E.Message);
      // The same object each time
      try
        A.Wait;
      except
        on F: Exception do
          WriteLn('a: same object ', E = F);
      end;
    end;
  end;
  WriteLn('a: ', Names[A.Status]);

  // Canceled before it waits: it runs until its first wait
  var B := TTask.Future<Integer>(
    function: Integer
    begin
      WriteLn('b: runs');
      TTask.CheckCanceled;
      Result := 1;
    end);
  B.Cancel;
  try
    WriteLn(B.Value);
  except
    on E: ECanceledError do
      WriteLn('b: ', E.Message, ' (', Names[B.Status], ')');
  end;

  // The children it started with TTask.Future are canceled too, the detached ones are not
  var Child: IFuture<string> := nil;
  var Free: IFuture<string> := nil;
  var C := TTask.Future(
    procedure
    begin
      Child := TTask.Future<string>(
        function: string
        begin
          Sleep(100);
          Result := 'child';
        end);
      Free := TTask.Detached<string>(
        function: string
        begin
          Sleep(100);
          Result := 'detached';
        end);
      Sleep(10000);
    end);
  TTask.Yield;
  C.Cancel;
  try
    C.Wait;
  except
    on E: ECanceledError do
      WriteLn('c: ', Names[C.Status]);
  end;
  try
    WriteLn(Child.Value);
  except
    on E: ECanceledError do
      WriteLn('c: child ', Names[Child.Status]);
  end;
  WriteLn('c: ', Free.Value);

  // A finished task: nothing happens
  var D := TTask.Future<Integer>(function: Integer begin Result := 4 end);
  WriteLn('d: ', D.Value);
  D.Cancel;
  WriteLn('d: ', Names[D.Status], ' ', D.Value);

  // A task canceling itself raises at its next wait; CheckCanceled raises without waiting
  var E := TTask.Future(
    procedure
    begin
      TTask.CheckCanceled;
      WriteLn('e: not canceled yet');
    end);
  E.Wait;
  var Self_: ITask := nil;
  Self_ := TTask.Future(
    procedure
    begin
      Self_.Cancel;
      WriteLn('f: canceled itself');
      try
        TTask.CheckCanceled;
      except
        on X: ECanceledError do
          WriteLn('f: CheckCanceled: ', X.Message);
      end;
      // Swallowed: the next wait raises again
      TTask.Yield;
      WriteLn('not reached');
    end);
  try
    Self_.Wait;
  except
    on X: ECanceledError do
      WriteLn('f: ', Names[Self_.Status]);
  end;

  // An ECanceledError raised by hand also makes the status Canceled
  var G := TTask.Future(
    procedure
    begin
      raise ECanceledError.Create('by hand');
    end);
  try
    G.Wait;
  except
    on X: ECanceledError do
      WriteLn('g: ', X.Message, ' (', Names[G.Status], ')');
  end;
end.
