unit Puy.Process;

interface

uses
  Puy.IO,
  Puy.IO.Pipes,
  Puy.IO.Pipes.Native,
  Puy.Isolates,
  Puy.Net.Sockets,
  Puy.OS,
  Puy.Process.Native,
  Puy.Signals,
  Puy.Tasks,
  System.Diagnostics,
  System.SysUtils;

type
  TChildProcess = class;

  TStdio = record
  private
    FMode: Integer;
    FPath: string;
    FAppend: Boolean;
    FStream: TIOStream;
    FChild: TChildProcess;
  public
    class function Inherit: TStdio; static;
    class function Null: TStdio; static;
    class function Pipe: TStdio; static;
    class function FromFile(const Path: string; Append: Boolean = False): TStdio; static;
    class function FromStream(const Stream: TIOStream): TStdio; static;
    class function FromChild(const Child: TChildProcess): TStdio; static;
    class function ToStdout: TStdio; static;
  end;

  TExitKind = (Exited, Signaled);

  TExitStatus = record
    Kind: TExitKind;
    Code: Cardinal;
    Signal: TSignal;
    SignalNumber: Integer;
    function Success: Boolean;
    function ToString: string;
  end;

  TProcessOutput = record
    Status: TExitStatus;
    Stdout: TBytes;
    Stderr: TBytes;
    function StdoutText(Encoding: TEncoding = nil): string;
    function StderrText(Encoding: TEncoding = nil): string;
  end;

  ECommandFailed = class(Exception)
  private
    FStatus: TExitStatus;
    FStderr: string;
  public
    constructor Create(const CommandLine: string; const Status: TExitStatus; const Stderr: string);
    property Status: TExitStatus read FStatus;
    property Stderr: string read FStderr;
  end;

  TChildProcess = class(TRefObject)
  private
    FHandle: TNativeChild;
    FExited: IFuture<TExitStatus>;
    FStdin, FStdout, FStderr: TIOStream;
    constructor Create(const Handle: TNativeChild);
    function GetPid: Cardinal;
  public
    property Pid: Cardinal read GetPid;
    property Stdin: TIOStream read FStdin;
    property Stdout: TIOStream read FStdout;
    property Stderr: TIOStream read FStderr;
    function Wait: TExitStatus;
    function TryWait(out Status: TExitStatus): Boolean;
    function Exited: IFuture<TExitStatus>;
    function Communicate: TProcessOutput; overload;
    function Communicate(const Input: TBytes): TProcessOutput; overload;
    procedure Terminate;
    procedure Kill;
    procedure SendSignal(Signal: TSignal); overload;
    procedure SendSignal(Number: Integer); overload;
    procedure TerminateGroup;
    procedure KillGroup;
  end;

  TCommand = class(TRefObject)
  private
    FProgram, FDir: string;
    FArgs: array of string;
    FEnv: array of TNativeEnvChange;
    FClearEnv: Boolean;
    FStdin, FStdout, FStderr: TStdio;
    FStdinSet, FStdoutSet, FStderrSet: Boolean;
    FInput: TBytes;
    FHasInput: Boolean;
    FOptions: TNativeSpawnOptions;
    FListeners: TArray<TTcpListener>;
    procedure ChangeEnv(const Name, Value: string; Remove: Boolean);
    function CommandLine: string;
    function Launch(
      const InIo, OutIo, ErrIo: TStdio;
      const Options: TNativeSpawnOptions
    ): TChildProcess;
    function LaunchSupervised(Pipes, Null: Boolean): TChildProcess;
    function Start(const Operation: string; DefaultOut: TStdio): TChildProcess;
  public
    constructor Create(const Program_: string);
    constructor CreateSelf;
    function Arg(const Value: string): TCommand;
    function Args(const Values: array of string): TCommand;
    function Env(const Name, Value: string): TCommand;
    function EnvRemove(const Name: string): TCommand;
    function EnvClear: TCommand;
    function Dir(const Path: string): TCommand;
    function Stdin(const Io: TStdio): TCommand;
    function Stdout(const Io: TStdio): TCommand;
    function Stderr(const Io: TStdio): TCommand;
    function Input(const Bytes: TBytes): TCommand; overload;
    function Input(const Text: string; Encoding: TEncoding = nil): TCommand; overload;
    function NewProcessGroup(Value: Boolean = True): TCommand;
    function KillOnParentExit(Value: Boolean = True): TCommand;
    function User(const Name: string): TCommand;
    function UserId(Uid: Cardinal; Gid: Cardinal): TCommand;
    function PassListener(const Listener: TTcpListener): TCommand;
    function Spawn: TChildProcess;
    function Output(Check: Boolean = True): TProcessOutput;
    function Status: TExitStatus;
  end;

  TProcesses = class abstract
  private
    class function GetReapOrphans: Boolean; static;
    class procedure SetReapOrphans(Value: Boolean); static;
  public
    class procedure BecomeSubreaper; static;
    class property ReapOrphans: Boolean read GetReapOrphans write SetReapOrphans;
  end;

  TRestartPolicy = (Always, OnFailure, Never);
  TChildOutput = (Prefixed, Inherit, Null, Callback);
  TChildState = (Starting, Running, Backoff, Stopping, Stopped, Exited, Fatal);

  TSupervisedChild = record
    Name: string;
    Command: TCommand;
    Restart: TRestartPolicy;
    StopTimeout: Integer;
    StartSeconds: Integer;
    Output: TChildOutput;
    OnLine: TProc<string, Boolean, string>;
    class function Create(const Name: string; const Command: TCommand): TSupervisedChild; static;
    class function CreateRole(const Name, Role: string): TSupervisedChild; overload; static;
    class function CreateRole(
      const Name, Role: string;
      const Args: array of string
    ): TSupervisedChild; overload; static;
  end;

  TChildInfo = record
    Name: string;
    State: TChildState;
    Pid: Cardinal;
    Restarts: Integer;
    LastExit: TExitStatus;
    Since: TDateTime;
  end;

  ESupervisorError = class(Exception);

  // A child of TSupervisor and where it is. Not part of the API.
  TSupervisorSlot = class(TRefObject)
  private
    FSpec: TSupervisedChild;
    FState: TChildState;
    FProcess: TChildProcess;
    FExited: IFuture<TExitStatus>;
    FPid: Cardinal;
    FRestarts: Integer;
    FLastExit: TExitStatus;
    // Why it last ended or failed to start ('': it has not)
    FLastFailure: string;
    FSince: TDateTime;
    // On the supervisor's clock (milliseconds): when it started, and when Starting or Backoff
    // ends
    FStartedAt: Int64;
    FDeadline: Int64;
    // The wait before the next restart (0: none yet)
    FDelay: Integer;
    // When the restarts within the restart period were
    FRestartTimes: TArray<Int64>;
    procedure SetState(Value: TChildState);
  end;

  TSupervisor = class(TRefObject)
  private
    FSlots: TArray<TSupervisorSlot>;
    FRunning: Boolean;
    FStopRequested: Boolean;
    FRestartRequests: TArray<string>;
    FWake: TChannel<Boolean>;
    FPumps: TArray<ITask>;
    FFailedPump: ITask;
    // Run ends because every child exited or was given up
    FAllDone: Boolean;
    FClock: TStopwatch;
    FNameWidth: Integer;
    FMaxRestarts: Integer;
    FRestartPeriod: Integer;
    FBackoffInitial: Integer;
    FBackoffMax: Integer;
    FHandleSignals: Boolean;
    function Find(const Name, Operation: string): TSupervisorSlot;
    function Now_: Int64;
    procedure Wake;
    procedure StartSlot(Slot: TSupervisorSlot);
    procedure StartPump(Slot: TSupervisorSlot; const Stream: TIOStream; IsStderr: Boolean);
    procedure ScheduleRestart(Slot: TSupervisorSlot; RanLong: Boolean);
    procedure SlotExited(Slot: TSupervisorSlot; const Status: TExitStatus);
    procedure StopSlot(Slot: TSupervisorSlot);
    procedure HandleRestarts;
    function AllDone: Boolean;
    procedure Supervise(const Watcher: TSignalWatcher);
    procedure FinishPumps;
    procedure SetMaxRestarts(Value: Integer);
    procedure SetRestartPeriod(Value: Integer);
    procedure SetBackoffInitial(Value: Integer);
    procedure SetBackoffMax(Value: Integer);
  public
    constructor Create;
    procedure Add(const Child: TSupervisedChild);
    procedure Run;
    procedure Stop;
    procedure Restart(const Name: string);
    procedure Signal(const Name: string; Signal: TSignal);
    procedure Kill(const Name: string);
    function Status: TArray<TChildInfo>;
    property MaxRestarts: Integer read FMaxRestarts write SetMaxRestarts;
    property RestartPeriod: Integer read FRestartPeriod write SetRestartPeriod;
    property BackoffInitial: Integer read FBackoffInitial write SetBackoffInitial;
    property BackoffMax: Integer read FBackoffMax write SetBackoffMax;
    property HandleSignals: Boolean read FHandleSignals write FHandleSignals;
  end;

// The environment variables that give a part of the program its role and the way back to the
// part that started it (Puy.Workers). Internal to the runtime and not part of the API: a child
// started by TCommand never inherits them, and only TAppWorker and TSupervisedChild.CreateRole
// set them.
const
  AppRoleVar = 'PUY_APP_ROLE';
  AppParentVar = 'PUY_APP_PARENT';
  AppTokenVar = 'PUY_APP_TOKEN';

// The command that starts this program again as a part with Role, Args as its parameters, or
// EArgumentException naming Operation when Role is not a role name. Not part of the API.
function AppRoleCommand(
  const Role: string;
  const Args: array of string;
  const Operation: string
): TCommand;

implementation

uses
  Puy.Runtime,
  System.Classes;

procedure CheckText(const Value, Operation, Field: string; AllowEmpty: Boolean);
begin
  if not AllowEmpty and (Value = '') then
    raise EArgumentException.Create(Operation + ': the ' + Field + ' is empty');
  if Pos(#0, Value) <> 0 then
    raise EArgumentException.Create(Operation + ': the ' + Field + ' contains #0');
end;

// The kinds of TStdio.FMode.
const
  StdioInherit = 0;
  StdioNull = 1;
  StdioPipe = 2;
  StdioFile = 3;
  StdioStream = 4;
  StdioChild = 5;
  StdioToStdout = 6;

// The kinds of TNativeStdio.Mode.
const
  NativeStdioHandle = 4;
  NativeStdioStdout = 5;

function StdioOf(Mode: Integer): TStdio;
begin
  Result := Default(TStdio);
  Result.FMode := Mode;
end;

class function TStdio.Inherit: TStdio;
begin
  Result := StdioOf(StdioInherit);
end;

class function TStdio.Null: TStdio;
begin
  Result := StdioOf(StdioNull);
end;

class function TStdio.Pipe: TStdio;
begin
  Result := StdioOf(StdioPipe);
end;

class function TStdio.FromFile(const Path: string; Append: Boolean): TStdio;
begin
  CheckText(Path, 'TStdio.FromFile', 'path', False);
  Result := StdioOf(StdioFile);
  Result.FPath := Path;
  Result.FAppend := Append;
end;

class function TStdio.FromStream(const Stream: TIOStream): TStdio;
begin
  if Stream = nil then
    raise EArgumentException.Create('TStdio.FromStream: the stream is nil');
  Result := StdioOf(StdioStream);
  Result.FStream := Stream;
end;

class function TStdio.FromChild(const Child: TChildProcess): TStdio;
begin
  if Child = nil then
    raise EArgumentException.Create('TStdio.FromChild: the child is nil');
  Result := StdioOf(StdioChild);
  Result.FChild := Child;
end;

class function TStdio.ToStdout: TStdio;
begin
  Result := StdioOf(StdioToStdout);
end;

function TExitStatus.Success: Boolean;
begin
  Result := (Kind = TExitKind.Exited) and (Code = 0);
end;

function TExitStatus.ToString: string;
const
  SignalNames: array[TSignal] of string = (
    'HUP',
    'INT',
    'QUIT',
    'ILL',
    'TRAP',
    'ABRT',
    'BUS',
    'FPE',
    'KILL',
    'USR1',
    'SEGV',
    'USR2',
    'PIPE',
    'ALRM',
    'TERM',
    'CHLD',
    'CONT',
    'STOP',
    'TSTP',
    'TTIN',
    'TTOU',
    'WINCH',
    ''
  );
begin
  if Kind = TExitKind.Exited then
  begin
    if Code >= $80000000 then
      Exit(Format('exit code 0x%.8X', [Int64(Code)]));
    Exit('exit code ' + IntToStr(Int64(Code)));
  end;
  if Signal = TSignal.sigOther then
    Exit('signal ' + IntToStr(SignalNumber));
  Result := 'signal SIG' + SignalNames[Signal];
end;

function DecodeText(const Bytes: TBytes; Encoding: TEncoding): string;
begin
  if Encoding = nil then
    Encoding := TEncoding.UTF8;
  Result := Encoding.GetString(Bytes);
end;

function TProcessOutput.StdoutText(Encoding: TEncoding): string;
begin
  Result := DecodeText(Stdout, Encoding);
end;

function TProcessOutput.StderrText(Encoding: TEncoding): string;
begin
  Result := DecodeText(Stderr, Encoding);
end;

constructor ECommandFailed.Create(
  const CommandLine: string;
  const Status: TExitStatus;
  const Stderr: string
);
begin
  inherited Create('`' + CommandLine + '` failed with ' + Status.ToString);
  FStatus := Status;
  FStderr := Stderr;
end;

// The most of the standard error that ECommandFailed keeps, in bytes.
const
  FailedStderrLimit = 4096;

// The last FailedStderrLimit bytes of Bytes as UTF-8, starting at a whole character.
function StderrTail(const Bytes: TBytes): string;
begin
  var Start := 0;
  if Length(Bytes) > FailedStderrLimit then
  begin
    Start := Length(Bytes) - FailedStderrLimit;
    // Skip the continuation bytes (10xxxxxx) of a character cut by the limit.
    var Skipped := 0;
    while (Skipped < 3) and (Start < Length(Bytes)) and ((Bytes[Start] and $C0) = $80) do
    begin
      Inc(Start);
      Inc(Skipped);
    end;
  end;
  Result := TEncoding.UTF8.GetString(Bytes, Start, Length(Bytes) - Start);
end;

// Reads Stream to its end.
function ReadAll(const Stream: TIOStream): TBytes;
const
  ChunkSize = 65536;
begin
  Result := nil;
  var Total := 0;
  var Chunk: TBytes;
  SetLength(Chunk, ChunkSize);
  var Count := Stream.Read(Chunk, 0, ChunkSize);
  while Count > 0 do
  begin
    if Total + Count > Length(Result) then
    begin
      var Capacity := Length(Result) * 2;
      if Capacity < Total + Count then
        Capacity := Total + Count;
      SetLength(Result, Capacity);
    end;
    BytesCopy(Result, Total, Chunk, 0, Count);
    Inc(Total, Count);
    Count := Stream.Read(Chunk, 0, ChunkSize);
  end;
  SetLength(Result, Total);
end;

// Writes Input to Stream and closes it. A child that exits without reading all of it is not an
// error.
procedure WriteInput(const Stream: TIOStream; const Input: TBytes);
begin
  try
    try
      if Length(Input) > 0 then
        Stream.Write(Input, 0, Length(Input));
    except
      on E: EInOutError do
        if E.ErrorKind <> TIOErrorKind.ekBrokenPipe then
          raise;
    end;
  finally
    Stream.Close;
  end;
end;

function ExitStatus(const Native: TNativeExitStatus): TExitStatus;
begin
  Result := Default(TExitStatus);
  if Native.Signaled then
  begin
    Result.Kind := TExitKind.Signaled;
    Result.Signal := TSignal(Native.SignalIndex);
    Result.SignalNumber := Native.SignalNumber;
  end
  else
    Result.Code := Native.Code;
end;

constructor TChildProcess.Create(const Handle: TNativeChild);
begin
  inherited Create;
  FHandle := Handle;
  Handle.Adopt;
  var Pipe := Handle.TakePipe(0);
  if Pipe <> nil then
    FStdin := TPipeWriter.Create(Pipe);
  Pipe := Handle.TakePipe(1);
  if Pipe <> nil then
    FStdout := TPipeReader.Create(Pipe);
  Pipe := Handle.TakePipe(2);
  if Pipe <> nil then
    FStderr := TPipeReader.Create(Pipe);
end;

function TChildProcess.GetPid: Cardinal;
begin
  Result := FHandle.Pid;
end;

function TChildProcess.Wait: TExitStatus;
begin
  Result := ExitStatus(FHandle.Wait);
end;

function TChildProcess.TryWait(out Status: TExitStatus): Boolean;
begin
  var NativeStatus := FHandle.TryWait;
  Status := ExitStatus(NativeStatus);
  Result := NativeStatus.Ready;
end;

function TChildProcess.Exited: IFuture<TExitStatus>;
begin
  if (FExited = nil) or (FExited.Status = TTaskStatus.Canceled) then
  begin
    // Capture only the native handle so the cached future cannot retain its owner.
    var Handle := FHandle;
    FExited := TTask.Detached<TExitStatus>(
      function: TExitStatus
      begin
        Result := ExitStatus(Handle.Wait);
      end
    );
  end;
  Result := FExited;
end;

// Kills Child on the way out of an exception. Best effort: a failed kill must not replace the
// exception being raised.
procedure KillQuietly(const Child: TChildProcess);
begin
  try
    Child.Kill;
  except
  end;
end;

function TChildProcess.Communicate: TProcessOutput;
begin
  Result := Communicate(nil);
end;

function TChildProcess.Communicate(const Input: TBytes): TProcessOutput;
begin
  if (Length(Input) > 0) and (FStdin = nil) then
    raise EInvalidOperation.Create('TChildProcess.Communicate: the standard input is not a pipe');
  var InStream := FStdin;
  var OutStream := FStdout;
  var ErrStream := FStderr;
  var InBytes := Input;
  var OutBytes: TBytes := nil;
  var ErrBytes: TBytes := nil;
  Result := Default(TProcessOutput);
  try
    TTask.Group(
      procedure(G: TTaskGroup)
      begin
        if InStream <> nil then
          G.Future(
            procedure
            begin
              WriteInput(InStream, InBytes);
            end
          );
        if ErrStream <> nil then
          G.Future(
            procedure
            begin
              ErrBytes := ReadAll(ErrStream);
              ErrStream.Close;
            end
          );
        if OutStream <> nil then
        begin
          OutBytes := ReadAll(OutStream);
          OutStream.Close;
        end;
      end
    );
    Result.Status := Wait;
  except
    // Nobody is left to take the child's result: do not leave it running.
    KillQuietly(Self);
    raise;
  end;
  Result.Stdout := OutBytes;
  Result.Stderr := ErrBytes;
end;

procedure TChildProcess.Terminate;
begin
  FHandle.Terminate(False);
end;

procedure TChildProcess.Kill;
begin
  FHandle.Kill(False);
end;

procedure TChildProcess.SendSignal(Signal: TSignal);
begin
  FHandle.SendSignal(Ord(Signal), True);
end;

procedure TChildProcess.SendSignal(Number: Integer);
begin
  FHandle.SendSignal(Number, False);
end;

procedure TChildProcess.TerminateGroup;
begin
  FHandle.Terminate(True);
end;

procedure TChildProcess.KillGroup;
begin
  FHandle.Kill(True);
end;

constructor TCommand.Create(const Program_: string);
begin
  inherited Create;
  CheckText(Program_, 'TCommand.Create', 'program name', False);
  FProgram := Program_;
end;

// The command that starts this program again: the executable, then what makes it run the same
// program (docs/spec/stdlib/Puy.Process/README.md 2.3).
constructor TCommand.CreateSelf;
begin
  inherited Create;
  var Command := TRuntime.SelfCommand;
  if Length(Command) = 0 then
  begin
    var Reason := ProcessUnavailable;
    if Reason = '' then
      Reason := 'this program cannot be started again';
    raise ENotSupportedException.Create('TCommand.CreateSelf: ' + Reason);
  end;
  FProgram := Command[0];
  SetLength(FArgs, Length(Command) - 1);
  for var I := 1 to High(Command) do
    FArgs[I - 1] := Command[I];
end;

function TCommand.Arg(const Value: string): TCommand;
begin
  CheckText(Value, 'TCommand.Arg', 'argument', True);
  var Index := Length(FArgs);
  SetLength(FArgs, Index + 1);
  FArgs[Index] := Value;
  Result := Self;
end;

function TCommand.Args(const Values: array of string): TCommand;
begin
  for var Value in Values do
    CheckText(Value, 'TCommand.Arg', 'argument', True);
  var Start := Length(FArgs);
  SetLength(FArgs, Start + Length(Values));
  for var I := 0 to High(Values) do
    FArgs[Start + I] := Values[I];
  Result := Self;
end;

procedure TCommand.ChangeEnv(const Name, Value: string; Remove: Boolean);
begin
  CheckProcessEnv(Name, Value);
  var Index := Length(FEnv);
  SetLength(FEnv, Index + 1);
  FEnv[Index].Name := Name;
  FEnv[Index].Value := Value;
  FEnv[Index].Remove := Remove;
end;

function TCommand.Env(const Name, Value: string): TCommand;
begin
  ChangeEnv(Name, Value, False);
  Result := Self;
end;

function TCommand.EnvRemove(const Name: string): TCommand;
begin
  ChangeEnv(Name, '', True);
  Result := Self;
end;

function TCommand.EnvClear: TCommand;
begin
  FClearEnv := True;
  FEnv := nil;
  Result := Self;
end;

function TCommand.Dir(const Path: string): TCommand;
begin
  CheckText(Path, 'TCommand.Dir', 'path', False);
  FDir := Path;
  Result := Self;
end;

// The checks of TCommand.Stdin / Stdout / Stderr that need no I/O.
procedure CheckStdio(const Io: TStdio; const Operation: string; Input, Error: Boolean);
begin
  if (Io.FMode = StdioToStdout) and not Error then
    raise EArgumentException.Create(Operation + ': TStdio.ToStdout is only for the standard error');
  if (Io.FMode = StdioChild) and not Input then
    raise EArgumentException.Create(
      Operation + ': TStdio.FromChild is only for the standard input'
    );
  if Io.FMode = StdioStream then
  begin
    if Input and not (Io.FStream is TPipeReader) then
      raise EArgumentException.Create(Operation + ': the stream is not the read end of a pipe');
    if not Input and not (Io.FStream is TPipeWriter) then
      raise EArgumentException.Create(Operation + ': the stream is not the write end of a pipe');
  end;
end;

function TCommand.Stdin(const Io: TStdio): TCommand;
begin
  CheckStdio(Io, 'TCommand.Stdin', True, False);
  FStdin := Io;
  FStdinSet := True;
  Result := Self;
end;

function TCommand.Stdout(const Io: TStdio): TCommand;
begin
  CheckStdio(Io, 'TCommand.Stdout', False, False);
  FStdout := Io;
  FStdoutSet := True;
  Result := Self;
end;

function TCommand.Stderr(const Io: TStdio): TCommand;
begin
  CheckStdio(Io, 'TCommand.Stderr', False, True);
  FStderr := Io;
  FStderrSet := True;
  Result := Self;
end;

function TCommand.Input(const Bytes: TBytes): TCommand;
begin
  FInput := Copy(Bytes);
  FHasInput := True;
  Result := Self;
end;

function TCommand.Input(const Text: string; Encoding: TEncoding): TCommand;
begin
  if Encoding = nil then
    Encoding := TEncoding.UTF8;
  FInput := Encoding.GetBytes(Text);
  FHasInput := True;
  Result := Self;
end;

function TCommand.NewProcessGroup(Value: Boolean): TCommand;
begin
  FOptions.NewProcessGroup := Value;
  Result := Self;
end;

function TCommand.KillOnParentExit(Value: Boolean): TCommand;
begin
  FOptions.KillOnParentExit := Value;
  Result := Self;
end;

function TCommand.User(const Name: string): TCommand;
begin
  CheckText(Name, 'TCommand.User', 'user name', False);
  FOptions.UserName := Name;
  FOptions.UserById := False;
  Result := Self;
end;

function TCommand.UserId(Uid: Cardinal; Gid: Cardinal): TCommand;
begin
  FOptions.UserName := '';
  FOptions.UserById := True;
  FOptions.Uid := Uid;
  FOptions.Gid := Gid;
  Result := Self;
end;

function TCommand.PassListener(const Listener: TTcpListener): TCommand;
begin
  if Listener = nil then
    raise EArgumentException.Create('TCommand.PassListener: the listener is nil');
  FListeners := FListeners + [Listener];
  Result := Self;
end;

function TCommand.Spawn: TChildProcess;
begin
  Result := Launch(FStdin, FStdout, FStderr, FOptions);
end;

// The stream that Io hands over to the child, or nil. FromChild takes the previous child's
// standard output away from it.
function HandedStream(const Io: TStdio): TIOStream;
begin
  Result := nil;
  if Io.FMode = StdioStream then
    Result := Io.FStream
  else if Io.FMode = StdioChild then
  begin
    Result := Io.FChild.FStdout;
    if Result = nil then
      raise EInvalidOperation.Create('TStdio.FromChild: the child has no standard output pipe');
    Io.FChild.FStdout := nil;
  end;
end;

// Takes the OS handle of Stream for the child, or nil without a stream.
function HandOver(const Stream: TIOStream; const Program_: string): TOSHandle;
begin
  Result := nil;
  if Stream = nil then
    Exit;
  try
    Result := Stream.DetachOSHandle;
  except
    on E: ENotSupportedException do
      raise EInvalidOperation.Create(
        'cannot start `' + Program_ +
            '`: the pipe end was already used and cannot be handed to a child on this host'
      );
  end;
end;

function NativeStdio(const Io: TStdio): TNativeStdio;
begin
  Result := Default(TNativeStdio);
  Result.Mode := Io.FMode;
  if (Io.FMode = StdioStream) or (Io.FMode = StdioChild) then
    Result.Mode := NativeStdioHandle
  else if Io.FMode = StdioToStdout then
    Result.Mode := NativeStdioStdout;
  Result.Path := Io.FPath;
  Result.Append := Io.FAppend;
end;

procedure CloseStream(const Stream: TIOStream);
begin
  if Stream <> nil then
    Stream.Close;
end;

// The changes to a child's environment: the role of a part of the program is removed first, so
// that a child does not take the role its parent was started with; Env set it again.
function ChildEnv(const Changes: array of TNativeEnvChange): TArray<TNativeEnvChange>;
begin
  var Names: TArray<string> := [AppRoleVar, AppParentVar, AppTokenVar];
  SetLength(Result, Length(Names) + Length(Changes));
  for var I := 0 to High(Names) do
  begin
    Result[I].Name := Names[I];
    Result[I].Value := '';
    Result[I].Remove := True;
  end;
  for var I := 0 to High(Changes) do
    Result[Length(Names) + I] := Changes[I];
end;

// Starts the child. The streams handed over are closed in the parent whether or not the child
// starts.
function TCommand.Launch(
  const InIo, OutIo, ErrIo: TStdio;
  const Options: TNativeSpawnOptions
): TChildProcess;
begin
  // Duplicates of the listeners' handles: the parent keeps listening on its own.
  var Listeners: TNativeListeners := nil;
  if Length(FListeners) > 0 then
  begin
    Listeners := NewListeners;
    for var Listener in FListeners do
      Listeners.Add(Listener.OSHandle);
  end;
  var InStream: TIOStream := nil;
  var OutStream: TIOStream := nil;
  var ErrStream: TIOStream := nil;
  try
    InStream := HandedStream(InIo);
    OutStream := HandedStream(OutIo);
    ErrStream := HandedStream(ErrIo);
    var InHandle := HandOver(InStream, FProgram);
    var OutHandle := HandOver(OutStream, FProgram);
    var ErrHandle := HandOver(ErrStream, FProgram);
    Result := TChildProcess.Create(
      SpawnChild(
        FProgram,
        FArgs,
        ChildEnv(FEnv),
        FClearEnv,
        FDir,
        [NativeStdio(InIo), NativeStdio(OutIo), NativeStdio(ErrIo)],
        InHandle,
        OutHandle,
        ErrHandle,
        Options,
        Listeners
      )
    );
  finally
    CloseStream(InStream);
    CloseStream(OutStream);
    CloseStream(ErrStream);
  end;
end;

// One word of CommandLine: quoted when it is empty or has a blank or a quote.
function QuoteWord(const Word: string): string;
begin
  var Plain := Word <> '';
  for var C in Word do
    if (C = ' ') or (C = #9) or (C = #10) or (C = #13) or (C = '''') or (C = '"') then
      Plain := False;
  if Plain then
    Exit(Word);
  Result := '''' + StringReplace(Word, '''', '''''', [TReplaceFlag.rfReplaceAll]) + '''';
end;

function TCommand.CommandLine: string;
begin
  Result := QuoteWord(FProgram);
  for var Value in FArgs do
    Result := Result + ' ' + QuoteWord(Value);
end;

// Starts the child for Output and Status. A stream not set explicitly is DefaultOut (standard
// output and error) or, for standard input, a pipe when Input is set.
function TCommand.Start(const Operation: string; DefaultOut: TStdio): TChildProcess;
begin
  var InIo := FStdin;
  if not FStdinSet then
  begin
    if FHasInput then
      InIo := TStdio.Pipe
    else if DefaultOut.FMode = StdioPipe then
      InIo := TStdio.Null
    else
      InIo := TStdio.Inherit;
  end
  else if FHasInput and (InIo.FMode <> StdioPipe) then
    raise EInvalidOperation.Create(
      Operation + ': Input is set but the standard input is not a pipe'
    );
  var OutIo := DefaultOut;
  if FStdoutSet then
    OutIo := FStdout;
  var ErrIo := DefaultOut;
  if FStderrSet then
    ErrIo := FStderr;
  Result := Launch(InIo, OutIo, ErrIo, FOptions);
end;

// Io, or null for a pipe nobody would read or write.
function UnpipedStdio(const Io: TStdio): TStdio;
begin
  Result := Io;
  if Io.FMode = StdioPipe then
    Result := TStdio.Null;
end;

// Starts the child for TSupervisor: in a new process group that ends with the parent, with the
// standard output and error as pipes (Pipes), as null (Null) or as the command sets them.
function TCommand.LaunchSupervised(Pipes, Null: Boolean): TChildProcess;
begin
  var Options := FOptions;
  Options.NewProcessGroup := True;
  Options.KillOnParentExit := True;
  var OutIo := UnpipedStdio(FStdout);
  var ErrIo := UnpipedStdio(FStderr);
  if Pipes then
  begin
    OutIo := TStdio.Pipe;
    ErrIo := TStdio.Pipe;
  end
  else if Null then
  begin
    OutIo := TStdio.Null;
    ErrIo := TStdio.Null;
  end;
  Result := Launch(UnpipedStdio(FStdin), OutIo, ErrIo, Options);
end;

function TCommand.Output(Check: Boolean): TProcessOutput;
begin
  var Child := Start('TCommand.Output', TStdio.Pipe);
  Result := Child.Communicate(FInput);
  if Check and not Result.Status.Success then
    raise ECommandFailed.Create(CommandLine, Result.Status, StderrTail(Result.Stderr));
end;

function TCommand.Status: TExitStatus;
begin
  var Child := Start('TCommand.Status', TStdio.Inherit);
  try
    // Nobody reads a pipe set for the output here: close it rather than let the child block.
    if Child.Stdout <> nil then
      Child.Stdout.Close;
    if Child.Stderr <> nil then
      Child.Stderr.Close;
    if Child.Stdin <> nil then
      WriteInput(Child.Stdin, FInput);
    Result := Child.Wait;
  except
    KillQuietly(Child);
    raise;
  end;
end;

class function TProcesses.GetReapOrphans: Boolean;
begin
  Result := Puy.Process.Native.ReapsOrphans;
end;

class procedure TProcesses.SetReapOrphans(Value: Boolean);
begin
  Puy.Process.Native.SetReapOrphans(Value);
end;

class procedure TProcesses.BecomeSubreaper;
begin
  Puy.Process.Native.BecomeSubreaper;
end;

{ TSupervisedChild }

class function TSupervisedChild.Create(
  const Name: string;
  const Command: TCommand
): TSupervisedChild;
begin
  Result := Default(TSupervisedChild);
  Result.Name := Name;
  Result.Command := Command;
  Result.Restart := TRestartPolicy.Always;
  Result.StopTimeout := 10000;
  Result.StartSeconds := 1000;
  Result.Output := TChildOutput.Prefixed;
end;

class function TSupervisedChild.CreateRole(const Name, Role: string): TSupervisedChild;
begin
  Result := CreateRole(Name, Role, []);
end;

class function TSupervisedChild.CreateRole(
  const Name, Role: string;
  const Args: array of string
): TSupervisedChild;
begin
  Result := Create(Name, AppRoleCommand(Role, Args, 'TSupervisedChild.CreateRole'));
end;

// The longest role name, in characters.
const
  AppRoleMaxLength = 64;

function AppRoleCommand(
  const Role: string;
  const Args: array of string;
  const Operation: string
): TCommand;
begin
  if Role = '' then
    raise EArgumentException.Create(Operation + ': the role is empty');
  if Length(Role) > AppRoleMaxLength then
    raise EArgumentException.Create(
      Operation + ': the role is longer than ' + IntToStr(AppRoleMaxLength) + ' characters'
    );
  for var C in Role do
    if not (((C >= 'A') and (C <= 'Z')) or ((C >= 'a') and (C <= 'z')) or
        ((C >= '0') and (C <= '9')) or
        (C = '-') or (C = '_')) then
      raise EArgumentException.Create(Operation + ': the role contains an invalid character');
  Result := TCommand.CreateSelf.Args(Args).Env(AppRoleVar, Role);
end;

{ TSupervisorSlot }

procedure TSupervisorSlot.SetState(Value: TChildState);
begin
  FState := Value;
  FSince := Now;
end;

{ TSupervisor }

// The longest line a child's output is cut at, in bytes.
const
  SupervisorLineLimit = 65536;
  // How long the end of Run waits for the output of the children to end, in milliseconds.
  SupervisorPumpGrace = 1000;

constructor TSupervisor.Create;
begin
  inherited Create;
  FMaxRestarts := 5;
  FRestartPeriod := 60000;
  FBackoffInitial := 1000;
  FBackoffMax := 30000;
  FHandleSignals := True;
end;

procedure CheckNotNegative(Value: Integer; const Name: string);
begin
  if Value < 0 then
    raise EArgumentOutOfRangeException.Create(Name + ' must be 0 or more');
end;

procedure TSupervisor.SetMaxRestarts(Value: Integer);
begin
  CheckNotNegative(Value, 'TSupervisor.MaxRestarts');
  FMaxRestarts := Value;
end;

procedure TSupervisor.SetRestartPeriod(Value: Integer);
begin
  CheckNotNegative(Value, 'TSupervisor.RestartPeriod');
  FRestartPeriod := Value;
end;

procedure TSupervisor.SetBackoffInitial(Value: Integer);
begin
  CheckNotNegative(Value, 'TSupervisor.BackoffInitial');
  FBackoffInitial := Value;
end;

procedure TSupervisor.SetBackoffMax(Value: Integer);
begin
  CheckNotNegative(Value, 'TSupervisor.BackoffMax');
  FBackoffMax := Value;
end;

procedure TSupervisor.Add(const Child: TSupervisedChild);
begin
  if FRunning then
    raise EInvalidOperation.Create('TSupervisor.Add: the supervisor is running');
  CheckText(Child.Name, 'TSupervisor.Add', 'name', False);
  for var Slot in FSlots do
    if Slot.FSpec.Name = Child.Name then
      raise EArgumentException.Create(
        'TSupervisor.Add: a child named `' + Child.Name +
            '` was already added'
      );
  if Child.Command = nil then
    raise EArgumentException.Create('TSupervisor.Add: the command is nil');
  CheckNotNegative(Child.StopTimeout, 'TSupervisor.Add: StopTimeout');
  CheckNotNegative(Child.StartSeconds, 'TSupervisor.Add: StartSeconds');
  if (Child.Output = TChildOutput.Callback) and not Assigned(Child.OnLine) then
    raise EArgumentException.Create('TSupervisor.Add: OnLine is nil for TChildOutput.Callback');
  var Slot := TSupervisorSlot.Create;
  Slot.FSpec := Child;
  Slot.FState := TChildState.Stopped;
  var Index := Length(FSlots);
  SetLength(FSlots, Index + 1);
  FSlots[Index] := Slot;
end;

function TSupervisor.Find(const Name, Operation: string): TSupervisorSlot;
begin
  for var Slot in FSlots do
    if Slot.FSpec.Name = Name then
      Exit(Slot);
  raise EArgumentException.Create(Operation + ': no child named `' + Name + '`');
end;

function TSupervisor.Now_: Int64;
begin
  Result := FClock.ElapsedMilliseconds;
end;

procedure TSupervisor.Wake;
begin
  if FWake <> nil then
    FWake.TrySend(True);
end;

procedure TSupervisor.Stop;
begin
  if not FRunning then
    Exit;
  FStopRequested := True;
  Wake;
end;

procedure TSupervisor.Restart(const Name: string);
begin
  Find(Name, 'TSupervisor.Restart');
  if not FRunning then
    raise EInvalidOperation.Create('TSupervisor.Restart: the supervisor is not running');
  var Index := Length(FRestartRequests);
  SetLength(FRestartRequests, Index + 1);
  FRestartRequests[Index] := Name;
  Wake;
end;

procedure TSupervisor.Signal(const Name: string; Signal: TSignal);
begin
  var Slot := Find(Name, 'TSupervisor.Signal');
  if (Slot.FProcess = nil) or
      not (Slot.FState in
      [
        TChildState.Starting,
        TChildState.Running,
        TChildState.Stopping
      ]) then
    raise EInvalidOperation.Create('TSupervisor.Signal: the child `' + Name + '` is not running');
  Slot.FProcess.SendSignal(Signal);
end;

// Kills the group of a running child at once, without waiting for it to end: Run then handles
// its end as a crash (or ends the stop that was waiting for it).
procedure TSupervisor.Kill(const Name: string);
begin
  var Slot := Find(Name, 'TSupervisor.Kill');
  if not FRunning then
    raise EInvalidOperation.Create('TSupervisor.Kill: the supervisor is not running');
  if (Slot.FProcess = nil) or
      not (Slot.FState in
      [
        TChildState.Starting,
        TChildState.Running,
        TChildState.Stopping
      ]) then
    raise EInvalidOperation.Create('TSupervisor.Kill: the child `' + Name + '` is not running');
  // Best effort, as when stopping: a child that already ended is handled as it is
  try
    Slot.FProcess.KillGroup;
  except
  end;
end;

function TSupervisor.Status: TArray<TChildInfo>;
begin
  SetLength(Result, Length(FSlots));
  for var I := 0 to High(FSlots) do
  begin
    var Slot := FSlots[I];
    Result[I] := Default(TChildInfo);
    Result[I].Name := Slot.FSpec.Name;
    Result[I].State := Slot.FState;
    Result[I].Pid := Slot.FPid;
    Result[I].Restarts := Slot.FRestarts;
    Result[I].LastExit := Slot.FLastExit;
    Result[I].Since := Slot.FSince;
  end;
end;

type
  TLineEmit = reference to procedure(const Bytes: TBytes; Start, Count: Integer);

// Hands Bytes[Start..Start + Count) to Emit in pieces of SupervisorLineLimit bytes at most, cut
// at the start of a character, until no more than SupervisorLineLimit bytes are left: the new
// start.
function EmitLong(const Emit: TLineEmit; const Bytes: TBytes; Start, Count: Integer): Integer;
begin
  while Count > SupervisorLineLimit do
  begin
    var Cut := SupervisorLineLimit;
    // Leave the character the limit splits, its first byte and continuation bytes (10xxxxxx),
    // to the next piece
    var Back := 0;
    while (Back < 3) and ((Bytes[Start + Cut - Back] and $C0) = $80) do
      Inc(Back);
    if (Back > 0) and ((Bytes[Start + Cut - Back] and $C0) = $C0) then
      Dec(Cut, Back);
    Emit(Bytes, Start, Cut);
    Inc(Start, Cut);
    Dec(Count, Cut);
  end;
  Result := Start;
end;

// Hands a line without its line feed to Emit: a carriage return before the line feed is not
// part of it, and a long one is cut.
procedure EmitLine(const Emit: TLineEmit; const Bytes: TBytes; Start, Count: Integer);
begin
  if (Count > 0) and (Bytes[Start + Count - 1] = 13) then
    Dec(Count);
  var Rest := EmitLong(Emit, Bytes, Start, Count);
  Emit(Bytes, Rest, Count - (Rest - Start));
end;

// Reads Stream to its end, handing each line to Emit.
procedure PumpLines(const Stream: TIOStream; const Emit: TLineEmit);
begin
  var Pending: TBytes;
  SetLength(Pending, SupervisorLineLimit * 2);
  var Count := 0;
  while True do
  begin
    var Read := 0;
    try
      Read := Stream.Read(Pending, Count, Length(Pending) - Count);
    except
      // Closed at the end of Run, or the pipe failed: the output ends there
      on E: EStreamError do Read := 0;
      on E: EInOutError do Read := 0;
    end;
    if Read <= 0 then
      Break;
    var Scan := Count;
    Inc(Count, Read);
    var Start := 0;
    for var I := Scan to Count - 1 do
      if Pending[I] = 10 then
      begin
        EmitLine(Emit, Pending, Start, I - Start);
        Start := I + 1;
      end;
    // A line without its line feed yet is cut once it is too long. A carriage return at the
    // end may be the one before the line feed: it does not count.
    var Tail := Count - Start;
    if (Tail > 0) and (Pending[Count - 1] = 13) then
      Dec(Tail);
    Start := EmitLong(Emit, Pending, Start, Tail);
    if Start > 0 then
    begin
      BytesCopy(Pending, 0, Pending, Start, Count - Start);
      Dec(Count, Start);
    end;
  end;
  if Count > 0 then
    EmitLine(Emit, Pending, 0, Count);
end;

procedure TSupervisor.StartPump(
  Slot: TSupervisorSlot;
  const Stream: TIOStream;
  IsStderr: Boolean
);
begin
  if Stream = nil then
    Exit;
  var Name := Slot.FSpec.Name;
  var OnLine: TProc<string, Boolean, string> := Slot.FSpec.OnLine;
  var Prefix := '';
  if Slot.FSpec.Output = TChildOutput.Prefixed then
    Prefix := Name + StringOfChar(' ', FNameWidth - Length(Name)) + ' | ';
  var Emit: TLineEmit;
  if Slot.FSpec.Output = TChildOutput.Callback then
    Emit :=
        procedure(const Bytes: TBytes; Start, Count: Integer)
        begin
          OnLine(Name, IsStderr, TEncoding.UTF8.GetString(Bytes, Start, Count));
        end
  else if IsStderr then
    Emit :=
        procedure(const Bytes: TBytes; Start, Count: Integer)
        begin
          WriteLn(ErrOutput, Prefix + TEncoding.UTF8.GetString(Bytes, Start, Count));
        end
  else
    Emit :=
        procedure(const Bytes: TBytes; Start, Count: Integer)
        begin
          WriteLn(Prefix + TEncoding.UTF8.GetString(Bytes, Start, Count));
        end;
  var Pump := TTask.Detached(
    procedure
    begin
      try
        PumpLines(Stream, Emit);
      finally
        Stream.Close;
      end;
    end
  );
  var Index := Length(FPumps);
  SetLength(FPumps, Index + 1);
  FPumps[Index] := Pump;
end;

// Starts the child of Slot. A child that cannot start is restarted like one that failed.
procedure TSupervisor.StartSlot(Slot: TSupervisorSlot);
begin
  // Starting a child waits for the host: other tasks see it starting meanwhile
  Slot.SetState(TChildState.Starting);
  var Process: TChildProcess := nil;
  try
    var Output := Slot.FSpec.Output;
    Process := Slot.FSpec.Command.LaunchSupervised(
      (Output = TChildOutput.Prefixed) or (Output = TChildOutput.Callback),
      Output = TChildOutput.Null
    );
  except
    on E: Exception do
    begin
      // Cancellation ends Run; so does a host or target that cannot start this child at all
      // (no process control, another user on Windows): restarting cannot help
      if (E is ECanceledError) or (E is ETimeoutError) or (E is EInterrupted) or
          (E is ENotSupportedException) then
      begin
        Slot.SetState(TChildState.Stopped);
        raise;
      end;
      Slot.FLastFailure := E.Message;
      Slot.FStartedAt := Now_;
      if Slot.FSpec.Restart = TRestartPolicy.Never then
        Slot.SetState(TChildState.Fatal)
      else
        ScheduleRestart(Slot, False);
      Exit;
    end;
  end;
  Slot.FProcess := Process;
  Slot.FPid := Process.Pid;
  Slot.FExited := Process.Exited;
  Slot.FStartedAt := Now_;
  Slot.FDeadline := Slot.FStartedAt + Slot.FSpec.StartSeconds;
  if Slot.FSpec.StartSeconds = 0 then
    Slot.SetState(TChildState.Running)
  else
    Slot.SetState(TChildState.Starting);
  StartPump(Slot, Process.Stdout, False);
  StartPump(Slot, Process.Stderr, True);
end;

// The child of Slot needs a restart: wait in Backoff, or give it up when it restarted too
// often. RanLong: it ran StartSeconds or longer.
procedure TSupervisor.ScheduleRestart(Slot: TSupervisorSlot; RanLong: Boolean);
begin
  var At := Now_;
  var Kept: TArray<Int64> := nil;
  for var Time in Slot.FRestartTimes do
    if At - Time < FRestartPeriod then
    begin
      SetLength(Kept, Length(Kept) + 1);
      Kept[High(Kept)] := Time;
    end;
  Slot.FRestartTimes := Kept;
  if Length(Kept) >= FMaxRestarts then
  begin
    Slot.SetState(TChildState.Fatal);
    Exit;
  end;
  SetLength(Slot.FRestartTimes, Length(Kept) + 1);
  Slot.FRestartTimes[High(Slot.FRestartTimes)] := At;
  if RanLong or (Slot.FDelay = 0) then
    Slot.FDelay := FBackoffInitial
  else if Slot.FDelay > FBackoffMax div 2 then
    Slot.FDelay := FBackoffMax
  else
    Slot.FDelay := Slot.FDelay * 2;
  if Slot.FDelay > FBackoffMax then
    Slot.FDelay := FBackoffMax;
  Slot.FDeadline := At + Slot.FDelay;
  Slot.SetState(TChildState.Backoff);
end;

procedure TSupervisor.SlotExited(Slot: TSupervisorSlot; const Status: TExitStatus);
begin
  Slot.FProcess := nil;
  Slot.FExited := nil;
  Slot.FLastExit := Status;
  Slot.FLastFailure := Status.ToString;
  var Again := False;
  case Slot.FSpec.Restart of
    TRestartPolicy.Always: Again := True;
    TRestartPolicy.OnFailure: Again := not Status.Success;
  end;
  if not Again then
    Slot.SetState(TChildState.Exited)
  else
    ScheduleRestart(Slot, Now_ - Slot.FStartedAt >= Slot.FSpec.StartSeconds);
end;

// Stops the child of Slot: SIGTERM to its group, then SIGKILL after StopTimeout. A child
// waiting to restart stops waiting.
procedure TSupervisor.StopSlot(Slot: TSupervisorSlot);
begin
  if Slot.FState = TChildState.Backoff then
  begin
    Slot.SetState(TChildState.Stopped);
    Exit;
  end;
  if (Slot.FProcess = nil) or
      not (Slot.FState in
      [
        TChildState.Starting,
        TChildState.Running,
        TChildState.Stopping
      ]) then
    Exit;
  // A stop that an exception cut short (Restart, then a deadline) already asked the child to
  // end and waited: it is killed at once now
  var Asked := Slot.FState <> TChildState.Stopping;
  Slot.SetState(TChildState.Stopping);
  var Exited := Slot.FExited;
  // Best effort: a failed send must not keep the other children running. A child that cannot
  // be asked to end (Windows cannot send Ctrl+Break to a child without the console) is killed
  // at once.
  if Asked then
    try
      Slot.FProcess.TerminateGroup;
    except
      Asked := False;
    end;
  var Timeout: Cardinal := 0;
  if Asked then
    Timeout := Cardinal(Slot.FSpec.StopTimeout);
  if TTask.Select([Exited, TTask.After(Timeout)]) <> 0 then
    try
      Slot.FProcess.KillGroup;
    except
    end;
  Slot.FLastExit := Exited.Value;
  Slot.FProcess := nil;
  Slot.FExited := nil;
  Slot.SetState(TChildState.Stopped);
end;

procedure TSupervisor.HandleRestarts;
begin
  while (Length(FRestartRequests) > 0) and not FStopRequested do
  begin
    var Name := FRestartRequests[0];
    FRestartRequests := Copy(FRestartRequests, 1, Length(FRestartRequests) - 1);
    var Slot := Find(Name, 'TSupervisor.Restart');
    StopSlot(Slot);
    Slot.FDelay := 0;
    Slot.FRestartTimes := nil;
    Inc(Slot.FRestarts);
    StartSlot(Slot);
  end;
end;

function TSupervisor.AllDone: Boolean;
begin
  for var Slot in FSlots do
    if not (Slot.FState in [TChildState.Exited, TChildState.Fatal]) then
      Exit(False);
  Result := True;
end;

// Watches the children until Stop, a signal, a failed callback or none is left to watch.
procedure TSupervisor.Supervise(const Watcher: TSignalWatcher);
begin
  var Woken := FWake.Receiving;
  var Signaled: ISelectCase<TSignal> := nil;
  if Watcher <> nil then
    Signaled := Watcher.Receiving;
  while True do
  begin
    HandleRestarts;
    if FStopRequested or (FFailedPump <> nil) then
      Exit;
    if AllDone then
    begin
      FAllDone := True;
      Exit;
    end;
    var At := Now_;
    var Due := False;
    for var Slot in FSlots do
      if (Slot.FState = TChildState.Starting) and (At >= Slot.FDeadline) then
        Slot.SetState(TChildState.Running)
      else if (Slot.FState = TChildState.Backoff) and (At >= Slot.FDeadline) then
      begin
        Inc(Slot.FRestarts);
        StartSlot(Slot);
        Due := True;
      end;
    if Due then
      Continue;

    // The pumps that ended without a failure are done with (a done one would be chosen again
    // and again)
    var Live: TArray<ITask> := nil;
    for var Pump in FPumps do
      if not Pump.IsDone or (Pump.Status = TTaskStatus.Failed) then
      begin
        SetLength(Live, Length(Live) + 1);
        Live[High(Live)] := Pump;
      end;
    FPumps := Live;

    // The cases: the wake, the signals, the children, the pumps, the timer
    var Cases: TArray<ISelectCase> := nil;
    var Owners: TArray<TSupervisorSlot> := nil;
    var Next: Int64 := -1;
    for var Slot in FSlots do
      if Slot.FState in [TChildState.Starting, TChildState.Running] then
      begin
        SetLength(Owners, Length(Owners) + 1);
        Owners[High(Owners)] := Slot;
        if (Slot.FState = TChildState.Starting) and ((Next < 0) or (Slot.FDeadline < Next)) then
          Next := Slot.FDeadline;
      end
      else if (Slot.FState = TChildState.Backoff) and ((Next < 0) or (Slot.FDeadline < Next)) then
        Next := Slot.FDeadline;
    var SignalCount := 0;
    if Signaled <> nil then
      SignalCount := 1;
    var TimerCount := 0;
    if Next >= 0 then
      TimerCount := 1;
    SetLength(Cases, 1 + SignalCount + Length(Owners) + Length(FPumps) + TimerCount);
    Cases[0] := Woken;
    if Signaled <> nil then
      Cases[1] := Signaled;
    var First := 1 + SignalCount;
    for var I := 0 to High(Owners) do
      Cases[First + I] := Owners[I].FExited;
    var FirstPump := First + Length(Owners);
    for var I := 0 to High(FPumps) do
      Cases[FirstPump + I] := FPumps[I];
    if Next >= 0 then
      Cases[High(Cases)] := TTask.After(Cardinal(Next - At));

    var Index := TTask.Select(Cases);
    if (Index >= First) and (Index < FirstPump) then
    begin
      var Slot := Owners[Index - First];
      SlotExited(Slot, Slot.FExited.Value);
    end
    else if (Index >= FirstPump) and (Index < FirstPump + Length(FPumps)) then
    begin
      if FPumps[Index - FirstPump].Status = TTaskStatus.Failed then
        FFailedPump := FPumps[Index - FirstPump];
    end
    else if (SignalCount = 1) and (Index = 1) then
    begin
      // SIGHUP is watched only so that it does not end the supervisor
      if Signaled.Value in [TSignal.sigInt, TSignal.sigTerm] then
        FStopRequested := True;
    end;
    // Otherwise Stop or Restart woke the loop
  end;
end;

// Lets the children's output end, for SupervisorPumpGrace at most, then stops reading it.
procedure TSupervisor.FinishPumps;
begin
  var Clock := TStopwatch.StartNew;
  for var Pump in FPumps do
  begin
    if not Pump.IsDone then
    begin
      var Left := SupervisorPumpGrace - Clock.ElapsedMilliseconds;
      if Left < 0 then
        Left := 0;
      TTask.Select([Pump, TTask.After(Cardinal(Left))]);
    end;
    if not Pump.IsDone then
      Pump.Cancel
    else if (Pump.Status = TTaskStatus.Failed) and (FFailedPump = nil) then
      FFailedPump := Pump;
  end;
  FPumps := nil;
end;

function GaveUpMessage(const Slots: TArray<TSupervisorSlot>): string;
begin
  Result := '';
  for var Slot in Slots do
    if Slot.FState = TChildState.Fatal then
    begin
      if Result <> '' then
        Result := Result + ', ';
      Result := Result + '`' + Slot.FSpec.Name + '` (' + Slot.FLastFailure + ')';
    end;
  if Result <> '' then
    Result := 'the supervisor gave up on ' + Result;
end;

procedure TSupervisor.Run;
begin
  if FRunning then
    raise EInvalidOperation.Create('TSupervisor.Run: the supervisor is already running');
  // Without the host's clock the supervisor cannot run: fail before anything starts
  FClock := TStopwatch.StartNew;
  FRunning := True;
  FStopRequested := False;
  FRestartRequests := nil;
  FFailedPump := nil;
  FAllDone := False;
  FPumps := nil;
  FWake := TChannel<Boolean>.Create(1);
  FNameWidth := 0;
  for var Slot in FSlots do
  begin
    if Length(Slot.FSpec.Name) > FNameWidth then
      FNameWidth := Length(Slot.FSpec.Name);
    Slot.FState := TChildState.Stopped;
    Slot.FPid := 0;
    Slot.FRestarts := 0;
    Slot.FLastExit := Default(TExitStatus);
    Slot.FLastFailure := '';
    Slot.FDelay := 0;
    Slot.FRestartTimes := nil;
  end;
  var Watcher: TSignalWatcher := nil;
  try
    // PID 1 inherits the orphans of the whole container
    if GetProcessId = 1 then
      TProcesses.ReapOrphans := True;
    if FHandleSignals then
      Watcher := TSignals.Watch([TSignal.sigHup, TSignal.sigInt, TSignal.sigTerm]);
    for var Slot in FSlots do
      if not FStopRequested then
        StartSlot(Slot);
    Supervise(Watcher);
  finally
    for var I := High(FSlots) downto 0 do
      StopSlot(FSlots[I]);
    FinishPumps;
    if Watcher <> nil then
      Watcher.Close;
    FWake := nil;
    FRunning := False;
  end;
  if FFailedPump <> nil then
  begin
    var Pump := FFailedPump;
    FFailedPump := nil;
    Pump.Wait;
  end;
  var Message := '';
  if FAllDone then
    Message := GaveUpMessage(FSlots);
  if Message <> '' then
    raise ESupervisorError.Create(Message);
end;

end.
