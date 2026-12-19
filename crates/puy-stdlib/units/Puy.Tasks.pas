unit Puy.Tasks;

// Lightweight tasks of an isolate (docs/spec/stdlib/Puy.Tasks/README.md, docs/spec/tasks.md).
// The VM keeps the tasks and the wait tokens only (docs/spec/bytecode.md 2.25): a task waits on
// a token until Pascal code here wakes it, or until the task it waits for finishes. The futures
// are written here over them. Tasks switch only where they wait, so nothing here needs a lock.
// A task group is a cancel scope of the VM (docs/spec/tasks.md 6.1): its children start under
// it, and a failure cancels it. The locks and TTask.Select (docs/spec/tasks.md 7.2, 7.3) wait on
// tokens too; the channels of Puy.Isolates use the waits and the queues declared here.

interface

uses
  System.SysUtils,
  System.TimeSpan;

type
  TTaskStatus = (Running, Completed, Failed, Canceled);

  TTimeoutOption = (AbandonBlocking);
  TTimeoutOptions = set of TTimeoutOption;

  ISelectCase = interface
  end;

  ISelectCase<T> = interface(ISelectCase)
    function Value: T;
  end;

  ITask = interface(ISelectCase)
    procedure Wait;
    procedure Cancel;
    function Status: TTaskStatus;
    function IsDone: Boolean;
  end;

  IFuture<T> = interface(ITask)
    function Value: T;
  end;

  // What follows up to TTaskGroup is shared with Puy.Isolates and is not part of the API
  // (docs/spec/stdlib/Puy.Tasks/README.md 1).

  // One wait of a task on a channel, a lock or TTask.Select: the first case that gets to it
  // takes it (Chosen), and wakes the task.
  TCaseWait = class(TRefObject)
  public
    Token: Int64;
    Task: Int64;
    // The index of the case that took the wait (-1: none yet)
    Chosen: Integer;
    // The case found its channel closed
    Closed: Boolean;
    // The wait is in the body of a channel moved out of the heap too (docs/spec/isolates.md
    // 14.1): a case of another isolate may take it, so Take asks the VM first
    Outer: Boolean;
    constructor Create;
    // Ends the wait in the bodies of channels, reading which case took it (once Outer is set;
    // the value given to a receiving case is kept for ChannelTake).
    procedure Settle;
  end;

  // An entry of a queue of waits: a wait, and the index of its case.
  TWaiter = class(TRefObject)
  public
    Wait: TCaseWait;
    Index: Integer;
    constructor Create(AWait: TCaseWait; AIndex: Integer);
    // Takes the wait for this case and wakes its task; False if another case took it first.
    function Take(AClosed: Boolean): Boolean;
  end;

  // A queue of waits, first in first out.
  TWaiterQueue = record
  private
    FItems: TArray<TWaiter>;
    FHead: Integer;
    FCount: Integer;
  public
    procedure Add(W: TWaiter);
    // The first waiter whose wait no case took yet, left in the queue (nil: none). The waiters
    // before it, taken by another case, leave the queue.
    function First: TWaiter;
    // Takes the first waiter out of the queue.
    procedure Drop;
    procedure Remove(W: TWaiter);
  end;

  // The cases of TTask.Select other than tasks.
  TSelectCaseBase = class abstract(TRefObject, ISelectCase)
  protected
    // Whether the case can be taken now without waiting.
    function Ready: Boolean; virtual; abstract;
    // Takes the case, which is ready; False if another isolate took what was there first
    // (docs/spec/isolates.md 14.1).
    function TakeNow: Boolean; virtual; abstract;
    // Puts the case in the queues of its channel for the wait W, as the case Index: the entry
    // put (nil: none). The select keeps the entries, not the case: a case may be given twice,
    // or be in the selects of two tasks at once.
    function Enlist(W: TCaseWait; Index: Integer): TWaiter; virtual; abstract;
    // Takes the entry E Enlist gave out of the queues again.
    procedure Delist(E: TWaiter); virtual; abstract;
    // The wait chose the case through the entry E: what the case got.
    procedure Chosen(E: TWaiter); virtual; abstract;
    // A select starts: the value of an earlier choice is forgotten.
    procedure Reset; virtual;
  end;

  // What the futures of every result type share: the task and how it ended.
  TTaskCore = class(TRefObject, ITask)
  private
    FTask: Int64;
    FStatus: TTaskStatus;
    FError: Exception;
    // When it failed (NextFailure)
    FFailSeq: Int64;
    // The exception was raised by Value / Wait / WaitForAll: no W0030
    FRetrieved: Boolean;
    // The scope of the group it is a child of (0: none): a failure cancels it, and the group
    // receives the exception
    FGroupScope: Int64;
  protected
    // Calls the task's function; an exception ends the task with it.
    procedure Execute; virtual; abstract;
    // Raises the exception the task ended with, if it did, as raised again here.
    procedure RaiseError;
    // Puts the frames of where E is raised again after those of where it was raised
    // (docs/spec/tasks.md 4).
    procedure RethrowTrace(E: Exception); virtual;
    // The future goes: E is the exception the task failed with that nobody read (nil: none),
    // warned of (W0030).
    procedure Unretrieved(E: Exception); virtual;
    // The caller of Value / Wait gave up waiting (its deadline, a cancellation); not called
    // for WaitForAll / WaitForAny / TTask.Select.
    procedure GaveUp; virtual;
    // WaitDone for Value / Wait: GaveUp when the wait raises.
    procedure WaitForValue;
  public
    destructor Destroy; override;
    // The body of the task (run by the procedure TaskSpawn was given).
    procedure Run;
    procedure Start(Parent: Int64);
    procedure WaitDone;
    procedure Wait;
    procedure Cancel;
    function Status: TTaskStatus;
    function IsDone: Boolean;
  end;

  // The children of TTask.Group (docs/spec/tasks.md 6.1); made by TTask.Group only.
  TTaskGroup = class(TRefObject)
  private
    FScope: Int64;
    FChildren: TArray<ITask>;
    FChildCount: Integer;
    FDone: Boolean;
    // How the body ended: its exception, and whether it counts as a failure
    FBodyError: Exception;
    FBodyFailed: Boolean;
    FBodySeq: Int64;
    // EDeadlockError raised at the end of the group (a cycle through its children)
    FWaitErrors: TArray<Exception>;
    FWaitSeqs: TArray<Int64>;
    procedure Enter;
    procedure Leave;
    procedure BodyEnded(E: Exception);
    procedure WaitChildren;
    procedure RaiseResult;
    procedure AddChild(const Child: ITask);
    procedure CheckOpen;
  public
    function Future<T>(const Fn: TFunc<T>): IFuture<T>; overload;
    function Future(const Proc: TProc): ITask; overload;
    procedure Cancel;
  end;

  TTask = class abstract
  public
    class function Future<T>(const Fn: TFunc<T>): IFuture<T>; overload; static;
    class function Future(const Proc: TProc): ITask; overload; static;
    class function Detached<T>(const Fn: TFunc<T>): IFuture<T>; overload; static;
    class function Detached(const Proc: TProc): ITask; overload; static;
    class procedure Group(const Body: TProc<TTaskGroup>); overload; static;
    class function Group<T>(const Body: TFunc<TTaskGroup, T>): T; overload; static;
    class procedure WithTimeout(
      Milliseconds: Cardinal;
      const Proc: TProc;
      Options: TTimeoutOptions = []
    ); overload; static;
    class function WithTimeout<T>(
      Milliseconds: Cardinal;
      const Fn: TFunc<T>;
      Options: TTimeoutOptions = []
    ): T; overload; static;
    class procedure WithTimeout(
      const Timeout: TTimeSpan;
      const Proc: TProc;
      Options: TTimeoutOptions = []
    ); overload; static;
    class function WithTimeout<T>(
      const Timeout: TTimeSpan;
      const Fn: TFunc<T>;
      Options: TTimeoutOptions = []
    ): T; overload; static;
    class procedure WaitForAll(const Tasks: array of ITask); static;
    class function WaitForAny(const Tasks: array of ITask): Integer; static;
    class function Select(const Cases: array of ISelectCase): Integer; static;
    class function TrySelect(const Cases: array of ISelectCase): Integer; static;
    class function After(Milliseconds: Cardinal): ISelectCase; static;
    class procedure CheckCanceled; static;
    class function TryGetTimeRemaining(out Remaining: TTimeSpan): Boolean; static;
    class procedure Yield; static;
  end;

  // The owners of a lock and the tasks waiting for it (docs/spec/tasks.md 7.2).
  TLockBase = class abstract(TRefObject)
  private
    // The lock's number in the VM's table of owners (0: none yet; given when a task first
    // waits, and the owners are told to the VM from then on)
    FId: Int64;
    FQueue: TWaiterQueue;
    procedure OwnerChanged(Task: Int64; Hold: Boolean);
    // Waits in the queue until a release hands the lock over, as Kind says (0: the only kind,
    // 1: read, 2: write).
    procedure WaitTurn(Kind: Integer);
  protected
    // Whether an owner finished without releasing the lock: it is never released then.
    function OwnerGone: Boolean; virtual; abstract;
    // Tells the VM the owners the lock has (when a task first waits for it).
    procedure TellOwners; virtual; abstract;
    // The queue changed without a release (a waiter left it): the waiters that can go on now
    // are handed the lock.
    procedure Regrant; virtual;
  public
    destructor Destroy; override;
  end;

  TMutex = class(TLockBase)
  private
    FOwner: Int64;
  protected
    function OwnerGone: Boolean; override;
    procedure TellOwners; override;
  public
    procedure Acquire;
    procedure Release;
  end;

  TRwLock = class(TLockBase)
  private
    FWriter: Int64;
    FReaders: TArray<Int64>;
    FReaderCount: Integer;
    function IsReader(Task: Int64): Boolean;
    procedure AddReader(Task: Int64);
    procedure GrantWaiting;
  protected
    function OwnerGone: Boolean; override;
    procedure TellOwners; override;
    procedure Regrant; override;
  public
    procedure AcquireRead;
    procedure ReleaseRead;
    procedure AcquireWrite;
    procedure ReleaseWrite;
  end;

  TSemaphore = class(TLockBase)
  private
    FCount: Integer;
  protected
    function OwnerGone: Boolean; override;
    procedure TellOwners; override;
  public
    constructor Create(Count: Integer);
    procedure Acquire;
    procedure Release;
  end;

implementation

const
  // The scope TaskSpawn starts a task under: none (detached), or the running task's
  // (docs/spec/bytecode.md 2.25); a task group's is its number
  NoScope = 0;
  CurrentScope = -1;
  // Whether a task keeps all the frames of where it was started, for the warning of an
  // exception never retrieved (W0030; docs/spec/tasks.md 10.2): a debug build only
  {$IFDEF RELEASE}
  FullStartTrace = False;
  {$ELSE}
  FullStartTrace = True;
{$ENDIF}

var
  // The failures so far: tells the order they happened in (docs/spec/tasks.md 6.1)
  FailureCount: Int64;

function NextFailure: Int64;
begin
  Inc(FailureCount);
  Result := FailureCount;
end;

type
  TProcTask = class(TTaskCore)
  private
    FProc: TProc;
  protected
    procedure Execute; override;
  public
    constructor Create(const Proc: TProc);
  end;

  TFutureTask<T> = class(TTaskCore, IFuture<T>)
  private
    FFn: TFunc<T>;
    FValue: T;
  protected
    procedure Execute; override;
  public
    constructor Create(const Fn: TFunc<T>);
    function Value: T;
  end;

{ TTaskCore }

destructor TTaskCore.Destroy;
var
  Unread: Exception;
begin
  // The last reference to the future: an exception nobody read is warned of (W0030); the
  // children of a group and the tasks canceled are not (docs/spec/tasks.md 10.2)
  if FTask <> 0 then
  begin
    Unread := nil;
    if (FStatus = TTaskStatus.Failed) and not FRetrieved and (FGroupScope = 0) then
      Unread := FError;
    Unretrieved(Unread);
  end;
  inherited;
end;

procedure TTaskCore.Run;
begin
  // The tasks waiting for this one are woken by the VM when the task finishes
  try
    Execute;
    FStatus := TTaskStatus.Completed;
  except
    on E: ECanceledError do
    begin
      FError := E;
      FStatus := TTaskStatus.Canceled;
    end;
    on E: Exception do
    begin
      FError := E;
      FStatus := TTaskStatus.Failed;
      FFailSeq := NextFailure;
      // A child that fails cancels the rest of its group (docs/spec/tasks.md 6.1)
      if FGroupScope <> 0 then
        ScopeCancel(FGroupScope);
    end;
  end;
end;

procedure TTaskCore.Start(Parent: Int64);
var
  Core: TTaskCore;
  Body: TProc;
begin
  // The task holds the future until it finishes (docs/spec/tasks.md 4)
  Core := Self;
  Body :=
      procedure
      begin
        Core.Run;
      end;
  FTask := TaskSpawn(Body, Parent, FullStartTrace);
end;

procedure TTaskCore.WaitDone;
begin
  while FStatus = TTaskStatus.Running do
    WaitTokenWaitFor(WaitTokenNew, FTask);
end;

procedure TTaskCore.RaiseError;
begin
  if FError <> nil then
  begin
    FRetrieved := True;
    RethrowTrace(FError);
    raise FError;
  end;
end;

procedure TTaskCore.RethrowTrace(E: Exception);
begin
  TaskRethrowTrace(E);
end;

procedure TTaskCore.Unretrieved(E: Exception);
begin
  TaskUnretrieved(FTask, E);
end;

procedure TTaskCore.GaveUp;
begin
end;

procedure TTaskCore.WaitForValue;
begin
  try
    WaitDone;
  except
    if not IsDone then
      GaveUp;
    raise;
  end;
end;

procedure TTaskCore.Wait;
begin
  WaitForValue;
  RaiseError;
end;

procedure TTaskCore.Cancel;
begin
  TaskCancel(FTask);
end;

function TTaskCore.Status: TTaskStatus;
begin
  Result := FStatus;
end;

function TTaskCore.IsDone: Boolean;
begin
  Result := FStatus <> TTaskStatus.Running;
end;

{ TProcTask }

constructor TProcTask.Create(const Proc: TProc);
begin
  inherited Create;
  FProc := Proc;
end;

procedure TProcTask.Execute;
var
  P: TProc;
begin
  // Let go of the procedure (and what it captured) once it has run
  P := FProc;
  FProc := nil;
  P();
end;

{ TFutureTask<T> }

constructor TFutureTask<T>.Create(const Fn: TFunc<T>);
begin
  inherited Create;
  FFn := Fn;
end;

procedure TFutureTask<T>.Execute;
var
  F: TFunc<T>;
begin
  F := FFn;
  FFn := nil;
  FValue := F();
end;

function TFutureTask<T>.Value: T;
begin
  WaitForValue;
  RaiseError;
  Result := FValue;
end;

{ TTask }

function StartFuture<T>(const Fn: TFunc<T>; Parent: Int64; const Name: string): IFuture<T>;
var
  F: TFutureTask<T>;
begin
  if not Assigned(Fn) then
    raise EArgumentNilException.Create(Name + ': the function is nil');
  F := TFutureTask<T>.Create(Fn);
  Result := F;
  F.Start(Parent);
end;

function StartProc(const Proc: TProc; Parent: Int64; const Name: string): ITask;
var
  P: TProcTask;
begin
  if not Assigned(Proc) then
    raise EArgumentNilException.Create(Name + ': the function is nil');
  P := TProcTask.Create(Proc);
  Result := P;
  P.Start(Parent);
end;

class function TTask.Future<T>(const Fn: TFunc<T>): IFuture<T>;
begin
  Result := StartFuture<T>(Fn, CurrentScope, 'TTask.Future');
end;

class function TTask.Future(const Proc: TProc): ITask;
begin
  Result := StartProc(Proc, CurrentScope, 'TTask.Future');
end;

class function TTask.Detached<T>(const Fn: TFunc<T>): IFuture<T>;
begin
  Result := StartFuture<T>(Fn, NoScope, 'TTask.Detached');
end;

class function TTask.Detached(const Proc: TProc): ITask;
begin
  Result := StartProc(Proc, NoScope, 'TTask.Detached');
end;

// The task behind an element of the argument of WaitForAll / WaitForAny.
function CoreOf(const Tasks: array of ITask; I: Integer; const Name: string): TTaskCore;
begin
  if Tasks[I] = nil then
    raise EArgumentNilException.Create(Name + ': element ' + IntToStr(I) + ' is nil');
  Result := Tasks[I] as TTaskCore;
end;

// Whether X is E itself or already in E.Suppressed: WaitForAll called again on the same tasks
// (or a task given twice) attaches each failure once.
function IsSuppressedIn(E, X: Exception): Boolean;
begin
  if E = X then
    Exit(True);
  for var S in E.Suppressed do
    if S = X then
      Exit(True);
  Result := False;
end;

class procedure TTask.WaitForAll(const Tasks: array of ITask);
var
  I: Integer;
  First: Exception;
  FirstCore: TTaskCore;
begin
  for I := 0 to High(Tasks) do
    CoreOf(Tasks, I, 'TTask.WaitForAll');
  for I := 0 to High(Tasks) do
    CoreOf(Tasks, I, 'TTask.WaitForAll').WaitDone;
  // The first failure in the order of the array, the others in its Suppressed; all of them
  // are retrieved (no W0030)
  First := nil;
  FirstCore := nil;
  for I := 0 to High(Tasks) do
    CoreOf(Tasks, I, 'TTask.WaitForAll').FRetrieved := True;
  for I := 0 to High(Tasks) do
    if CoreOf(Tasks, I, 'TTask.WaitForAll').FError <> nil then
      if First = nil then
      begin
        FirstCore := CoreOf(Tasks, I, 'TTask.WaitForAll');
        First := FirstCore.FError;
      end
      else if not IsSuppressedIn(First, CoreOf(Tasks, I, 'TTask.WaitForAll').FError) then
        AddSuppressed(First, CoreOf(Tasks, I, 'TTask.WaitForAll').FError);
  if First <> nil then
  begin
    FirstCore.RethrowTrace(First);
    raise First;
  end;
end;

class function TTask.WaitForAny(const Tasks: array of ITask): Integer;
var
  I: Integer;
  Ids: TArray<Int64>;
begin
  Result := -1;
  if Length(Tasks) = 0 then
    raise EArgumentException.Create('TTask.WaitForAny needs at least one task');
  SetLength(Ids, Length(Tasks));
  for I := 0 to High(Tasks) do
    Ids[I] := CoreOf(Tasks, I, 'TTask.WaitForAny').FTask;
  while True do
  begin
    for I := 0 to High(Tasks) do
      if CoreOf(Tasks, I, 'TTask.WaitForAny').IsDone then
        Exit(I);
    // Woken when one of them finishes (docs/spec/tasks.md 6.2)
    WaitTokenWaitTasks(WaitTokenNew, Ids, False);
  end;
end;

{ TTaskGroup }

procedure TTaskGroup.Enter;
begin
  FScope := ScopePush(-1, False);
end;

procedure TTaskGroup.Leave;
begin
  FDone := True;
  ScopePop;
end;

procedure TTaskGroup.CheckOpen;
begin
  if FDone then
    raise EInvalidOperation.Create('the task group has already finished');
end;

procedure TTaskGroup.AddChild(const Child: ITask);
var
  I, N: Integer;
  Core: TTaskCore;
begin
  if FChildCount = Length(FChildren) then
  begin
    // Only the failed children matter once they are done (RaiseResult): let the others go, so
    // that a group that starts children for a long time (a server) does not grow with them.
    N := 0;
    for I := 0 to FChildCount - 1 do
    begin
      Core := FChildren[I] as TTaskCore;
      if not Core.IsDone or (Core.FStatus = TTaskStatus.Failed) then
      begin
        FChildren[N] := FChildren[I];
        Inc(N);
      end;
    end;
    for I := N to FChildCount - 1 do
      FChildren[I] := nil;
    FChildCount := N;
    // Grow only when at least half is still in use, which keeps the cost per child constant.
    if FChildCount * 2 >= Length(FChildren) then
      SetLength(FChildren, FChildCount * 2 + 4);
  end;
  FChildren[FChildCount] := Child;
  Inc(FChildCount);
end;

function TTaskGroup.Future<T>(const Fn: TFunc<T>): IFuture<T>;
var
  F: TFutureTask<T>;
begin
  CheckOpen;
  if not Assigned(Fn) then
    raise EArgumentNilException.Create('TTaskGroup.Future: the function is nil');
  F := TFutureTask<T>.Create(Fn);
  Result := F;
  F.FGroupScope := FScope;
  F.Start(FScope);
  AddChild(F);
end;

function TTaskGroup.Future(const Proc: TProc): ITask;
var
  P: TProcTask;
begin
  CheckOpen;
  if not Assigned(Proc) then
    raise EArgumentNilException.Create('TTaskGroup.Future: the function is nil');
  P := TProcTask.Create(Proc);
  Result := P;
  P.FGroupScope := FScope;
  P.Start(FScope);
  AddChild(P);
end;

procedure TTaskGroup.Cancel;
begin
  if not FDone then
    ScopeCancel(FScope);
end;

procedure TTaskGroup.BodyEnded(E: Exception);
begin
  FBodyError := E;
  // The group's own cancellation is not a failure (docs/spec/tasks.md 6.1)
  if not (E is ECanceledError) then
  begin
    FBodyFailed := True;
    FBodySeq := NextFailure;
  end;
  ScopeCancel(FScope);
end;

procedure TTaskGroup.WaitChildren;
var
  Ids: TArray<Int64>;
  I, N: Integer;
  Core: TTaskCore;
begin
  while True do
  begin
    SetLength(Ids, FChildCount);
    N := 0;
    for I := 0 to FChildCount - 1 do
    begin
      Core := FChildren[I] as TTaskCore;
      if not Core.IsDone then
      begin
        Ids[N] := Core.FTask;
        Inc(N);
      end;
    end;
    if N = 0 then
      Exit;
    SetLength(Ids, N);
    // Neither a deadline nor a cancellation ends this wait; a cycle through the children is a
    // failure of the group, which then cancels them and waits on
    try
      WaitTokenWaitTasks(WaitTokenNew, Ids, True);
    except
      on E: EDeadlockError do
      begin
        SetLength(FWaitErrors, Length(FWaitErrors) + 1);
        FWaitErrors[High(FWaitErrors)] := E;
        SetLength(FWaitSeqs, Length(FWaitSeqs) + 1);
        FWaitSeqs[High(FWaitSeqs)] := NextFailure;
        ScopeCancel(FScope);
      end;
    end;
  end;
end;

procedure TTaskGroup.RaiseResult;
var
  Errors: TArray<Exception>;
  Seqs: TArray<Int64>;
  FromChild: TArray<Boolean>;
  N, I, J: Integer;
  Core: TTaskCore;
  E: Exception;
  S: Int64;
  C: Boolean;
begin
  // The failures in the order they happened: the body's, the children's, the group's own
  SetLength(Errors, FChildCount + Length(FWaitErrors) + 1);
  SetLength(Seqs, Length(Errors));
  SetLength(FromChild, Length(Errors));
  N := 0;
  if FBodyFailed then
  begin
    Errors[N] := FBodyError;
    Seqs[N] := FBodySeq;
    Inc(N);
  end;
  for I := 0 to FChildCount - 1 do
  begin
    Core := FChildren[I] as TTaskCore;
    if Core.FStatus = TTaskStatus.Failed then
    begin
      Errors[N] := Core.FError;
      Seqs[N] := Core.FFailSeq;
      FromChild[N] := True;
      Inc(N);
    end;
  end;
  for I := 0 to High(FWaitErrors) do
  begin
    Errors[N] := FWaitErrors[I];
    Seqs[N] := FWaitSeqs[I];
    Inc(N);
  end;
  for I := 1 to N - 1 do
  begin
    E := Errors[I];
    S := Seqs[I];
    C := FromChild[I];
    J := I - 1;
    while (J >= 0) and (Seqs[J] > S) do
    begin
      Errors[J + 1] := Errors[J];
      Seqs[J + 1] := Seqs[J];
      FromChild[J + 1] := FromChild[J];
      Dec(J);
    end;
    Errors[J + 1] := E;
    Seqs[J + 1] := S;
    FromChild[J + 1] := C;
  end;
  if N > 0 then
  begin
    for I := 1 to N - 1 do
      if not IsSuppressedIn(Errors[0], Errors[I]) then
        AddSuppressed(Errors[0], Errors[I]);
    // A child's exception shows where the group ended after the task boundary
    if FromChild[0] then
      TaskRethrowTrace(Errors[0]);
    raise Errors[0];
  end;
  // No failure: the body's own exception (a cancellation), if any
  if FBodyError <> nil then
    raise FBodyError;
end;

class procedure TTask.Group(const Body: TProc<TTaskGroup>);
var
  G: TTaskGroup;
begin
  if not Assigned(Body) then
    raise EArgumentNilException.Create('TTask.Group: the function is nil');
  G := TTaskGroup.Create;
  G.Enter;
  try
    try
      Body(G);
    except
      on E: Exception do
        G.BodyEnded(E);
    end;
    // The group does not end before its children (docs/spec/tasks.md 6.1)
    G.WaitChildren;
  finally
    G.Leave;
  end;
  G.RaiseResult;
end;

class function TTask.Group<T>(const Body: TFunc<TTaskGroup, T>): T;
var
  G: TTaskGroup;
begin
  Result := Default(T);
  if not Assigned(Body) then
    raise EArgumentNilException.Create('TTask.Group: the function is nil');
  G := TTaskGroup.Create;
  G.Enter;
  try
    try
      Result := Body(G);
    except
      on E: Exception do
        G.BodyEnded(E);
    end;
    G.WaitChildren;
  finally
    G.Leave;
  end;
  G.RaiseResult;
end;

// Calls Proc in a cancel scope whose deadline is Nanos nanoseconds from now
// (docs/spec/tasks.md 5.1); the scope is left however Proc ends.
procedure RunInScope(Nanos: Int64; Options: TTimeoutOptions; const Proc: TProc);
begin
  if not Assigned(Proc) then
    raise EArgumentNilException.Create('TTask.WithTimeout: the function is nil');
  ScopePush(Nanos, TTimeoutOption.AbandonBlocking in Options);
  try
    Proc();
  finally
    ScopePop;
  end;
end;

function CallInScope<T>(Nanos: Int64; Options: TTimeoutOptions; const Fn: TFunc<T>): T;
begin
  if not Assigned(Fn) then
    raise EArgumentNilException.Create('TTask.WithTimeout: the function is nil');
  ScopePush(Nanos, TTimeoutOption.AbandonBlocking in Options);
  try
    Result := Fn();
  finally
    ScopePop;
  end;
end;

// The nanoseconds of a time limit given as a TTimeSpan.
function TimeoutNanos(const Timeout: TTimeSpan): Int64;
begin
  if Timeout.Ticks < 0 then
    raise EArgumentOutOfRangeException.Create('TTask.WithTimeout: the timeout is negative');
  if Timeout.Ticks > High(Int64) div 100 then
    Result := High(Int64)
  else
    Result := Timeout.Ticks * 100;
end;

class procedure TTask.WithTimeout(
  Milliseconds: Cardinal;
  const Proc: TProc;
  Options: TTimeoutOptions
);
begin
  RunInScope(Int64(Milliseconds) * 1000000, Options, Proc);
end;

class function TTask.WithTimeout<T>(
  Milliseconds: Cardinal;
  const Fn: TFunc<T>;
  Options: TTimeoutOptions
): T;
begin
  Result := CallInScope<T>(Int64(Milliseconds) * 1000000, Options, Fn);
end;

class procedure TTask.WithTimeout(
  const Timeout: TTimeSpan;
  const Proc: TProc;
  Options: TTimeoutOptions
);
begin
  RunInScope(TimeoutNanos(Timeout), Options, Proc);
end;

class function TTask.WithTimeout<T>(
  const Timeout: TTimeSpan;
  const Fn: TFunc<T>;
  Options: TTimeoutOptions
): T;
begin
  Result := CallInScope<T>(TimeoutNanos(Timeout), Options, Fn);
end;

class procedure TTask.CheckCanceled;
begin
  TaskCheckCanceled;
end;

// The time to the first deadline of the running task's cancel scopes (docs/spec/tasks.md 5.1);
// False with no deadline. TaskStat(2) gives it in nanoseconds (-1: none).
class function TTask.TryGetTimeRemaining(out Remaining: TTimeSpan): Boolean;
begin
  var Nanos := TaskStat(2);
  Result := Nanos >= 0;
  if Result then
    Remaining := TTimeSpan.Create(Nanos div 100)
  else
    Remaining := TTimeSpan.Zero;
end;

class procedure TTask.Yield;
begin
  TaskYield;
end;

const
  // The operations of ChannelOp on a wait (docs/spec/bytecode.md 2.26)
  ChanTake = 5;
  ChanSettle = 6;

var
  // No body: the operations on a wait name none
  NoBody: TFrozenRef;

{ TCaseWait }

constructor TCaseWait.Create;
begin
  inherited Create;
  Token := WaitTokenNew;
  Task := TaskCurrent;
  Chosen := -1;
end;

procedure TCaseWait.Settle;
var
  S: Int64;
begin
  if not Outer then
    Exit;
  Outer := False;
  S := ChannelOp(ChanSettle, NoBody, Token, 0);
  if S >= 0 then
  begin
    Chosen := Integer(S div 2);
    Closed := Odd(S);
  end;
end;

{ TWaiter }

constructor TWaiter.Create(AWait: TCaseWait; AIndex: Integer);
begin
  inherited Create;
  Wait := AWait;
  Index := AIndex;
end;

function TWaiter.Take(AClosed: Boolean): Boolean;
begin
  if Wait.Chosen >= 0 then
    Exit(False);
  if Wait.Outer and (ChannelOp(ChanTake, NoBody, Wait.Token, Index * 2 + Ord(AClosed)) = 0) then
    Exit(False);
  Wait.Chosen := Index;
  Wait.Closed := AClosed;
  WaitTokenWake(Wait.Token);
  Result := True;
end;

{ TWaiterQueue }

procedure TWaiterQueue.Add(W: TWaiter);
var
  I: Integer;
begin
  if FHead + FCount = Length(FItems) then
  begin
    // Move the waiters to the front before growing
    if FHead > 0 then
    begin
      for I := 0 to FCount - 1 do
        FItems[I] := FItems[FHead + I];
      for I := FCount to FHead + FCount - 1 do
        FItems[I] := nil;
      FHead := 0;
    end;
    if FCount = Length(FItems) then
      SetLength(FItems, FCount * 2 + 4);
  end;
  FItems[FHead + FCount] := W;
  Inc(FCount);
end;

function TWaiterQueue.First: TWaiter;
begin
  while FCount > 0 do
  begin
    Result := FItems[FHead];
    if Result.Wait.Chosen < 0 then
      Exit;
    Drop;
  end;
  Result := nil;
end;

procedure TWaiterQueue.Drop;
begin
  FItems[FHead] := nil;
  Inc(FHead);
  Dec(FCount);
  if FCount = 0 then
    FHead := 0;
end;

procedure TWaiterQueue.Remove(W: TWaiter);
var
  I, J: Integer;
begin
  for I := FHead to FHead + FCount - 1 do
    if FItems[I] = W then
    begin
      for J := I to FHead + FCount - 2 do
        FItems[J] := FItems[J + 1];
      FItems[FHead + FCount - 1] := nil;
      Dec(FCount);
      if FCount = 0 then
        FHead := 0;
      Exit;
    end;
end;

{ TSelectCaseBase }

procedure TSelectCaseBase.Reset;
begin
end;

type
  // The time case of TTask.Select (TTask.After)
  TAfterCase = class(TSelectCaseBase)
  private
    FNanos: Int64;
  protected
    function Ready: Boolean; override;
    function TakeNow: Boolean; override;
    function Enlist(W: TCaseWait; Index: Integer): TWaiter; override;
    procedure Delist(E: TWaiter); override;
    procedure Chosen(E: TWaiter); override;
  end;

function TAfterCase.Ready: Boolean;
begin
  // Measured from when the select starts waiting: only no time at all is ready at once
  Result := FNanos = 0;
end;

function TAfterCase.TakeNow: Boolean;
begin
  Result := True;
end;

function TAfterCase.Enlist(W: TCaseWait; Index: Integer): TWaiter;
begin
  Result := nil;
end;

procedure TAfterCase.Delist(E: TWaiter);
begin
end;

procedure TAfterCase.Chosen(E: TWaiter);
begin
end;

class function TTask.After(Milliseconds: Cardinal): ISelectCase;
var
  C: TAfterCase;
begin
  C := TAfterCase.Create;
  C.FNanos := Int64(Milliseconds) * 1000000;
  Result := C;
end;

// Whether a case of a select is ready now (a task case when its task has finished).
function CaseReady(const C: ISelectCase): Boolean;
begin
  if C is TTaskCore then
    Result := TTaskCore(C).IsDone
  else
    Result := TSelectCaseBase(C).Ready;
end;

// Waits on all the cases at once until one is ready (docs/spec/tasks.md 7.3): the index of the
// case chosen, its operation done; -1 if none turned out to be (the select looks again).
function WaitCases(
  const Cases: array of ISelectCase;
  var Timed: Boolean;
  var Start: Int64
): Integer;
var
  W: TCaseWait;
  Ids: TArray<Int64>;
  Entries: TArray<TWaiter>;
  Ready: TArray<Integer>;
  I, N: Integer;
  At, Now: Int64;
begin
  W := TCaseWait.Create;
  SetLength(Ids, Length(Cases));
  SetLength(Entries, Length(Cases));
  N := 0;
  At := -1;
  for I := 0 to High(Cases) do
    if Cases[I] is TTaskCore then
    begin
      Ids[N] := TTaskCore(Cases[I]).FTask;
      Inc(N);
    end
    else if Cases[I] is TAfterCase then
    begin
      // The time is measured from when the select first waits, on the program's clock
      if not Timed then
      begin
        Start := ClockMono;
        Timed := True;
      end;
      if (At < 0) or (Start + TAfterCase(Cases[I]).FNanos < At) then
        At := Start + TAfterCase(Cases[I]).FNanos;
    end;
  SetLength(Ids, N);
  try
    for I := 0 to High(Cases) do
      if not (Cases[I] is TTaskCore) then
        Entries[I] := TSelectCaseBase(Cases[I]).Enlist(W, I);
    try
      WaitTokenSelect(W.Token, Ids, At);
    except
      // A channel took the wait before the task went on: its operation is done, and a deadline
      // or a cancellation raises at the next wait instead (docs/spec/tasks.md 7.3). Taken by
      // Close, the deadline or the cancellation goes first
      W.Settle;
      if (W.Chosen < 0) or W.Closed then
        raise;
    end;
  finally
    // Out of the bodies of the channels outside the heap first: no case is taken after it
    W.Settle;
    for I := 0 to High(Cases) do
      if Entries[I] <> nil then
        TSelectCaseBase(Cases[I]).Delist(Entries[I]);
  end;
  if W.Chosen >= 0 then
  begin
    TSelectCaseBase(Cases[W.Chosen]).Chosen(Entries[W.Chosen]);
    Exit(W.Chosen);
  end;
  // Woken by the end of a task or by the time
  Now := 0;
  if Timed then
    Now := ClockMono;
  SetLength(Ready, Length(Cases));
  N := 0;
  for I := 0 to High(Cases) do
    if ((Cases[I] is TTaskCore) and TTaskCore(Cases[I]).IsDone) or
        ((Cases[I] is TAfterCase) and (Now >= Start + TAfterCase(Cases[I]).FNanos)) then
    begin
      Ready[N] := I;
      Inc(N);
    end;
  if N = 0 then
    Exit(-1);
  Result := Ready[SelectRandom(N)];
end;

function DoSelect(const Cases: array of ISelectCase; Wait: Boolean; const Name: string): Integer;
var
  Ready: TArray<Integer>;
  I, N: Integer;
  Timed: Boolean;
  Start: Int64;
begin
  Result := -1;
  Timed := False;
  Start := 0;
  if Length(Cases) = 0 then
    raise EArgumentException.Create(Name + ' needs at least one case');
  for I := 0 to High(Cases) do
  begin
    if Cases[I] = nil then
      raise EArgumentNilException.Create(Name + ': element ' + IntToStr(I) + ' is nil');
    if not ((Cases[I] is TTaskCore) or (Cases[I] is TSelectCaseBase)) then
      raise EArgumentException.Create(
        Name + ': element ' + IntToStr(I) +
            ' is not a case made by Puy.Tasks or Puy.Isolates'
      );
  end;
  for I := 0 to High(Cases) do
    if Cases[I] is TSelectCaseBase then
      TSelectCaseBase(Cases[I]).Reset;
  SetLength(Ready, Length(Cases));
  while True do
  begin
    N := 0;
    for I := 0 to High(Cases) do
      if CaseReady(Cases[I]) then
      begin
        Ready[N] := I;
        Inc(N);
      end;
    if N > 0 then
    begin
      // Several ready: one at random, so that none starves (docs/spec/tasks.md 7.3)
      Result := Ready[SelectRandom(N)];
      // Another isolate took what was there first: look again
      if not (Cases[Result] is TTaskCore) and not TSelectCaseBase(Cases[Result]).TakeNow then
        Continue;
      Exit;
    end;
    if not Wait then
      Exit(-1);
    Result := WaitCases(Cases, Timed, Start);
    if Result >= 0 then
      Exit;
  end;
end;

class function TTask.Select(const Cases: array of ISelectCase): Integer;
begin
  Result := DoSelect(Cases, True, 'TTask.Select');
end;

class function TTask.TrySelect(const Cases: array of ISelectCase): Integer;
begin
  Result := DoSelect(Cases, False, 'TTask.TrySelect');
end;

{ TLockBase }

var
  // The numbers given to the locks so far
  LockCount: Int64;

const
  AbandonedLock = 'the task holding the lock finished without releasing it';

destructor TLockBase.Destroy;
begin
  if FId <> 0 then
    LockOwner(FId, 0, False);
  inherited;
end;

procedure TLockBase.OwnerChanged(Task: Int64; Hold: Boolean);
begin
  if FId <> 0 then
    LockOwner(FId, Task, Hold);
end;

procedure TLockBase.Regrant;
begin
end;

procedure TLockBase.WaitTurn(Kind: Integer);
var
  W: TCaseWait;
  E: TWaiter;
begin
  // From the first wait on, the VM knows the owners: a wait for them closes a cycle, and the
  // end of one wakes the waiters (docs/spec/tasks.md 7.2, 9.2)
  if FId = 0 then
  begin
    Inc(LockCount);
    FId := LockCount;
    TellOwners;
  end;
  W := TCaseWait.Create;
  E := TWaiter.Create(W, Kind);
  FQueue.Add(E);
  try
    while W.Chosen < 0 do
    begin
      try
        WaitTokenWaitLock(W.Token, FId);
      except
        // The lock was handed over before the task went on: it keeps the lock, and a deadline
        // or a cancellation raises at the next wait instead
        if W.Chosen < 0 then
          raise;
      end;
      if (W.Chosen < 0) and OwnerGone then
        raise EDeadlockError.Create(AbandonedLock);
    end;
  finally
    if W.Chosen < 0 then
    begin
      FQueue.Remove(E);
      Regrant;
    end;
  end;
end;

{ TMutex }

function TMutex.OwnerGone: Boolean;
begin
  Result := (FOwner <> 0) and not TaskAlive(FOwner);
end;

procedure TMutex.TellOwners;
begin
  if FOwner <> 0 then
    LockOwner(FId, FOwner, True);
end;

procedure TMutex.Acquire;
var
  Me: Int64;
begin
  Me := TaskCurrent;
  if FOwner = Me then
    raise EDeadlockError.Create('TMutex.Acquire: the task already holds this lock');
  if OwnerGone then
    raise EDeadlockError.Create(AbandonedLock);
  if FOwner = 0 then
  begin
    FOwner := Me;
    OwnerChanged(Me, True);
    Exit;
  end;
  // Release makes the first waiter the owner (no one jumps the queue)
  WaitTurn(0);
end;

procedure TMutex.Release;
var
  Me: Int64;
  N: TWaiter;
begin
  Me := TaskCurrent;
  if FOwner <> Me then
    raise EInvalidOperation.Create('TMutex.Release: the task does not hold this lock');
  OwnerChanged(Me, False);
  FOwner := 0;
  N := FQueue.First;
  if N <> nil then
  begin
    FQueue.Drop;
    FOwner := N.Wait.Task;
    OwnerChanged(FOwner, True);
    N.Take(False);
  end;
end;

{ TRwLock }

const
  ReadTurn = 1;
  WriteTurn = 2;

function TRwLock.IsReader(Task: Int64): Boolean;
var
  I: Integer;
begin
  for I := 0 to FReaderCount - 1 do
    if FReaders[I] = Task then
      Exit(True);
  Result := False;
end;

procedure TRwLock.AddReader(Task: Int64);
begin
  if FReaderCount = Length(FReaders) then
    SetLength(FReaders, FReaderCount * 2 + 4);
  FReaders[FReaderCount] := Task;
  Inc(FReaderCount);
  OwnerChanged(Task, True);
end;

function TRwLock.OwnerGone: Boolean;
var
  I: Integer;
begin
  if (FWriter <> 0) and not TaskAlive(FWriter) then
    Exit(True);
  for I := 0 to FReaderCount - 1 do
    if not TaskAlive(FReaders[I]) then
      Exit(True);
  Result := False;
end;

procedure TRwLock.TellOwners;
var
  I: Integer;
begin
  if FWriter <> 0 then
    LockOwner(FId, FWriter, True);
  for I := 0 to FReaderCount - 1 do
    LockOwner(FId, FReaders[I], True);
end;

procedure TRwLock.Regrant;
begin
  GrantWaiting;
end;

// Hands the lock to the waiters in the order they came: readers until a writer, or the writer
// first in the queue when nobody holds the lock (docs/spec/tasks.md 7.2).
procedure TRwLock.GrantWaiting;
var
  N: TWaiter;
begin
  while True do
  begin
    N := FQueue.First;
    if N = nil then
      Exit;
    if N.Index = WriteTurn then
    begin
      if (FWriter = 0) and (FReaderCount = 0) then
      begin
        FQueue.Drop;
        FWriter := N.Wait.Task;
        OwnerChanged(FWriter, True);
        N.Take(False);
      end;
      Exit;
    end;
    if FWriter <> 0 then
      Exit;
    FQueue.Drop;
    AddReader(N.Wait.Task);
    N.Take(False);
  end;
end;

procedure TRwLock.AcquireRead;
var
  Me: Int64;
begin
  Me := TaskCurrent;
  if (FWriter = Me) or IsReader(Me) then
    raise EDeadlockError.Create('TRwLock.AcquireRead: the task already holds this lock');
  if OwnerGone then
    raise EDeadlockError.Create(AbandonedLock);
  // A reader does not go before a writer that came earlier
  if (FWriter = 0) and (FQueue.First = nil) then
  begin
    AddReader(Me);
    Exit;
  end;
  WaitTurn(ReadTurn);
end;

procedure TRwLock.AcquireWrite;
var
  Me: Int64;
begin
  Me := TaskCurrent;
  if (FWriter = Me) or IsReader(Me) then
    raise EDeadlockError.Create('TRwLock.AcquireWrite: the task already holds this lock');
  if OwnerGone then
    raise EDeadlockError.Create(AbandonedLock);
  if (FWriter = 0) and (FReaderCount = 0) and (FQueue.First = nil) then
  begin
    FWriter := Me;
    OwnerChanged(Me, True);
    Exit;
  end;
  WaitTurn(WriteTurn);
end;

procedure TRwLock.ReleaseRead;
var
  Me: Int64;
  I: Integer;
begin
  Me := TaskCurrent;
  if not IsReader(Me) then
    raise EInvalidOperation.Create('TRwLock.ReleaseRead: the task does not hold this lock');
  I := 0;
  while FReaders[I] <> Me do
    Inc(I);
  FReaders[I] := FReaders[FReaderCount - 1];
  Dec(FReaderCount);
  OwnerChanged(Me, False);
  GrantWaiting;
end;

procedure TRwLock.ReleaseWrite;
var
  Me: Int64;
begin
  Me := TaskCurrent;
  if FWriter <> Me then
    raise EInvalidOperation.Create('TRwLock.ReleaseWrite: the task does not hold this lock');
  FWriter := 0;
  OwnerChanged(Me, False);
  GrantWaiting;
end;

{ TSemaphore }

constructor TSemaphore.Create(Count: Integer);
begin
  inherited Create;
  if Count < 0 then
    raise EArgumentOutOfRangeException.Create(
      'TSemaphore.Create: count ' + IntToStr(Count) +
          ' is negative'
    );
  FCount := Count;
end;

function TSemaphore.OwnerGone: Boolean;
begin
  Result := False;
end;

procedure TSemaphore.TellOwners;
begin
end;

procedure TSemaphore.Acquire;
begin
  if (FCount > 0) and (FQueue.First = nil) then
  begin
    Dec(FCount);
    Exit;
  end;
  WaitTurn(0);
end;

procedure TSemaphore.Release;
var
  N: TWaiter;
begin
  // The count goes to the first waiter (no one jumps the queue)
  N := FQueue.First;
  if N <> nil then
  begin
    FQueue.Drop;
    N.Take(False);
  end
  else
    Inc(FCount);
end;

end.
