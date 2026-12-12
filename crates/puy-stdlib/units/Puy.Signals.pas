unit Puy.Signals;

// Receiving signals (docs/spec/stdlib/Puy.Signals/README.md).

interface

uses
  Puy.Signals.Native,
  Puy.Tasks,
  System.SysUtils;

type
  TSignal = (
    sigHup,
    sigInt,
    sigQuit,
    sigIll,
    sigTrap,
    sigAbrt,
    sigBus,
    sigFpe,
    sigKill,
    sigUsr1,
    sigSegv,
    sigUsr2,
    sigPipe,
    sigAlrm,
    sigTerm,
    sigChld,
    sigCont,
    sigStop,
    sigTstp,
    sigTtin,
    sigTtou,
    sigWinch,
    sigOther
  );
  TSignalSet = set of TSignal;

  // What follows up to TSignalWatcher is not part of the API.

  // The host's queue of a watcher, and the waits of TTask.Select on it. The task that hands
  // the signals to the selects holds this, not the watcher, so that dropping the last
  // reference to the watcher still closes it.
  TSignalQueue = class(TRefObject)
  private
    FHandle: TNativeSignalWatch;
    FWaiters: TWaiterQueue;
    FPumping: Boolean;
    FClosed: Boolean;
    procedure CheckOpen;
    procedure StartPump;
    procedure Pump;
    procedure Close;
  end;

  TSignalWatcher = class(TRefObject)
  private
    FQueue: TSignalQueue;
    constructor Create(const Handle: TNativeSignalWatch);
  public
    destructor Destroy; override;
    function Receive: TSignal;
    function TryReceive(out Signal: TSignal): Boolean;
    function Receiving: ISelectCase<TSignal>;
    procedure Close;
  end;

  TSignals = class abstract
  private
    class function GetShutdownGrace: Integer; static;
    class procedure SetShutdownGrace(Value: Integer); static;
  public
    class function Watch(const Signals: TSignalSet): TSignalWatcher; static;
    class property ShutdownGrace: Integer read GetShutdownGrace write SetShutdownGrace;
  end;

implementation

const
  // Keep in sync with ORDINALS in puy-stdlib-ext's src/units/puy_signals.rs (the signals the
  // host can watch, by their ordinals of TSignal).
  Watchable: TSignalSet = [
    TSignal.sigHup,
    TSignal.sigInt,
    TSignal.sigQuit,
    TSignal.sigUsr1,
    TSignal.sigUsr2,
    TSignal.sigTerm,
    TSignal.sigChld,
    TSignal.sigWinch
  ];
  SignalNames: array[TSignal] of string = (
    'sigHup',
    'sigInt',
    'sigQuit',
    'sigIll',
    'sigTrap',
    'sigAbrt',
    'sigBus',
    'sigFpe',
    'sigKill',
    'sigUsr1',
    'sigSegv',
    'sigUsr2',
    'sigPipe',
    'sigAlrm',
    'sigTerm',
    'sigChld',
    'sigCont',
    'sigStop',
    'sigTstp',
    'sigTtin',
    'sigTtou',
    'sigWinch',
    'sigOther'
  );
  ClosedWatcher = 'the signal watcher is closed';

type
  // A wait of a select on a watcher, and the signal handed to it.
  TSignalWaiter = class(TWaiter)
  public
    Value: TSignal;
  end;

  TSignalCase = class(TSelectCaseBase, ISelectCase<TSignal>)
  private
    FQueue: TSignalQueue;
    FValue: TSignal;
    // Chosen with a signal, or because the watcher was closed
    FHasValue: Boolean;
    FClosed: Boolean;
  protected
    function Ready: Boolean; override;
    function TakeNow: Boolean; override;
    function Enlist(W: TCaseWait; Index: Integer): TWaiter; override;
    procedure Delist(E: TWaiter); override;
    procedure Chosen(E: TWaiter); override;
    procedure Reset; override;
  public
    function Value: TSignal;
  end;

{ TSignalQueue }

procedure TSignalQueue.CheckOpen;
begin
  if FClosed then
    raise EInvalidOperation.Create(ClosedWatcher);
end;

procedure TSignalQueue.StartPump;
var
  Q: TSignalQueue;
begin
  if FPumping then
    Exit;
  FPumping := True;
  Q := Self;
  TTask.Detached(
    procedure
    begin
      Q.Pump;
    end
  );
end;

// Hands the queued signals to the selects waiting on the watcher, until none waits. A signal
// stays in the host's queue until a waiter takes it.
procedure TSignalQueue.Pump;
var
  W: TWaiter;
  N: Integer;
begin
  try
    while not FClosed and (FWaiters.First <> nil) do
    begin
      FHandle.WaitReady;
      W := FWaiters.First;
      N := FHandle.Peek;
      if (W = nil) or (N < 0) then
        Continue;
      TSignalWaiter(W).Value := TSignal(N);
      // A wait another case took (from another isolate) leaves the queue
      if W.Take(False) then
        FHandle.TryNext;
      FWaiters.Drop;
    end;
  except
    // Closed (Close told the waiters), or the program ends. The host's wait fails for no other
    // reason: a native watcher only fails once closed, and a silent one never completes.
  end;
  FPumping := False;
end;

procedure TSignalQueue.Close;
var
  W: TWaiter;
begin
  if FClosed then
    Exit;
  FClosed := True;
  FHandle.Close;
  W := FWaiters.First;
  while W <> nil do
  begin
    W.Take(True);
    FWaiters.Drop;
    W := FWaiters.First;
  end;
end;

{ TSignalWatcher }

constructor TSignalWatcher.Create(const Handle: TNativeSignalWatch);
begin
  inherited Create;
  FQueue := TSignalQueue.Create;
  FQueue.FHandle := Handle;
end;

destructor TSignalWatcher.Destroy;
begin
  if FQueue <> nil then
    FQueue.Close;
  inherited;
end;

function TSignalWatcher.Receive: TSignal;
var
  N: Integer;
begin
  FQueue.CheckOpen;
  N := FQueue.FHandle.TryNext;
  while N < 0 do
  begin
    FQueue.FHandle.WaitReady;
    N := FQueue.FHandle.TryNext;
  end;
  Result := TSignal(N);
end;

function TSignalWatcher.TryReceive(out Signal: TSignal): Boolean;
var
  N: Integer;
begin
  FQueue.CheckOpen;
  N := FQueue.FHandle.TryNext;
  Result := N >= 0;
  if Result then
    Signal := TSignal(N)
  else
    Signal := Default(TSignal);
end;

function TSignalWatcher.Receiving: ISelectCase<TSignal>;
var
  C: TSignalCase;
begin
  FQueue.CheckOpen;
  C := TSignalCase.Create;
  C.FQueue := FQueue;
  Result := C;
end;

procedure TSignalWatcher.Close;
begin
  FQueue.Close;
end;

{ TSignalCase }

function TSignalCase.Ready: Boolean;
begin
  Result := FQueue.FClosed or (FQueue.FHandle.Peek >= 0);
end;

function TSignalCase.TakeNow: Boolean;
var
  N: Integer;
begin
  if FQueue.FClosed then
  begin
    FClosed := True;
    Exit(True);
  end;
  N := FQueue.FHandle.TryNext;
  Result := N >= 0;
  if Result then
  begin
    FValue := TSignal(N);
    FHasValue := True;
  end;
end;

function TSignalCase.Enlist(W: TCaseWait; Index: Integer): TWaiter;
begin
  Result := TSignalWaiter.Create(W, Index);
  FQueue.FWaiters.Add(Result);
  FQueue.StartPump;
end;

procedure TSignalCase.Delist(E: TWaiter);
begin
  FQueue.FWaiters.Remove(E);
end;

procedure TSignalCase.Chosen(E: TWaiter);
begin
  if E.Wait.Closed then
    FClosed := True
  else
  begin
    FValue := TSignalWaiter(E).Value;
    FHasValue := True;
  end;
end;

procedure TSignalCase.Reset;
begin
  FValue := Default(TSignal);
  FHasValue := False;
  FClosed := False;
end;

function TSignalCase.Value: TSignal;
begin
  if FClosed then
    raise EInvalidOperation.Create(ClosedWatcher);
  if not FHasValue then
    raise EInvalidOperation.Create('the receive case was not chosen by the last TTask.Select');
  Result := FValue;
end;

{ TSignals }

class function TSignals.Watch(const Signals: TSignalSet): TSignalWatcher;
var
  Ordinals: TArray<Integer>;
  S: TSignal;
  N: Integer;
begin
  if Signals = [] then
    raise EArgumentException.Create('TSignals.Watch: the set of signals is empty');
  SetLength(Ordinals, Ord(High(TSignal)) + 1);
  N := 0;
  for S := Low(TSignal) to High(TSignal) do
    if S in Signals then
    begin
      if not (S in Watchable) then
        raise EArgumentException.Create(
          'TSignals.Watch: ' + SignalNames[S] +
              ' cannot be watched'
        );
      Ordinals[N] := Ord(S);
      Inc(N);
    end;
  SetLength(Ordinals, N);
  Result := TSignalWatcher.Create(WatchSignals(Ordinals));
end;

class function TSignals.GetShutdownGrace: Integer;
begin
  Result := Puy.Signals.Native.GetShutdownGrace;
end;

class procedure TSignals.SetShutdownGrace(Value: Integer);
begin
  // The grace period is the program's: only the main isolate sets it
  if IsolateInfo(0) = 0 then
    raise EInvalidOperation.Create(
      'the shutdown grace period can only be changed in the main isolate'
    );
  if Value < 0 then
    raise EArgumentOutOfRangeException.Create(
      'TSignals.ShutdownGrace: the grace period must be 0 or more'
    );
  Puy.Signals.Native.SetShutdownGrace(Value);
end;

end.
