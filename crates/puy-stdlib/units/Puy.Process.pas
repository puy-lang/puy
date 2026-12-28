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

  /// Where a standard stream of a `TCommand` comes from or goes to.
  TStdio = record
  private
    FMode: Integer;
    FPath: string;
    FAppend: Boolean;
    FStream: TIOStream;
    FChild: TChildProcess;
  public
    /// The stream of this program: the default of `Spawn`.
    class function Inherit: TStdio; static;
    /// Nothing to read; what is written is dropped.
    class function Null: TStdio; static;
    /// A pipe to this program: `Stdin`, `Stdout` or `Stderr` of the `TChildProcess`. Read what the
    /// child writes, or it stops when the pipe is full; `Communicate` and `Output` do.
    class function Pipe: TStdio; static;
    /// A file, opened at each start: to read for the standard input, else to write, created or
    /// emptied, or with `Append` kept and written at its end. A relative path starts at the working
    /// directory of this program, not at `Dir`.
    class function FromFile(const Path: string; Append: Boolean = False): TStdio; static;
    /// An end of a pipe (`TPipeReader`, `TPipeWriter`), which moves to the child: it is closed
    /// here, even if the start fails, so the command can start only once.
    class function FromStream(const Stream: TIOStream): TStdio; static;
    /// For the standard input: what `Child` writes to its standard output, which must be a `Pipe`,
    /// as `|` of a shell. From the start of this command on, `Child.Stdout` is `nil`.
    class function FromChild(const Child: TChildProcess): TStdio; static;
    /// For the standard error: the same place as the standard output, as `2>&1` of a shell.
    class function ToStdout: TStdio; static;
  end;

  /// How a process ended: with an exit code, or by a signal (not on Windows).
  TExitKind = (Exited, Signaled);

  /// How a process ended.
  TExitStatus = record
    Kind: TExitKind;
    /// The exit code; 0 when a signal ended it.
    Code: Cardinal;
    /// The signal that ended it, if `Kind` is `Signaled`; `sigOther` for one without a name, which
    /// `SignalNumber` tells.
    Signal: TSignal;
    SignalNumber: Integer;
    /// Whether it ended with the exit code 0.
    function Success: Boolean;
    /// Such as `exit code 1` or `signal SIGKILL`.
    function ToString: string;
  end;

  /// What a command wrote and how it ended.
  TProcessOutput = record
    Status: TExitStatus;
    Stdout: TBytes;
    Stderr: TBytes;
    /// `Stdout` as text, in UTF-8 unless `Encoding` is given. Line breaks at the end are kept.
    function StdoutText(Encoding: TEncoding = nil): string;
    /// `Stderr` as text, in UTF-8 unless `Encoding` is given.
    function StderrText(Encoding: TEncoding = nil): string;
  end;

  /// Raised by `TCommand.Output` when the command did not end with the exit code 0. The message has
  /// the command and how it ended, but not what it wrote.
  ECommandFailed = class(Exception)
  private
    FStatus: TExitStatus;
    FStderr: string;
  public
    constructor Create(const CommandLine: string; const Status: TExitStatus; const Stderr: string);
    property Status: TExitStatus read FStatus;
    /// The last 4096 bytes of the standard error, as text.
    property Stderr: string read FStderr;
  end;

  /// A process that `TCommand.Spawn` started. Dropping it does not stop the process, and leaves no
  /// zombie behind.
  ///
  /// The methods that send a signal send nothing once the process has ended. On Windows only
  /// `Kill`, `KillGroup` and, for a child on the same console, `Terminate` and `TerminateGroup`
  /// work.
  TChildProcess = class(TRefObject)
  private
    FHandle: TNativeChild;
    FExited: IFuture<TExitStatus>;
    FStdin, FStdout, FStderr: TIOStream;
    constructor Create(const Handle: TNativeChild);
    function GetPid: Cardinal;
  public
    /// Keeps its value after the process has ended, when the OS may give the number to another.
    property Pid: Cardinal read GetPid;
    /// The pipe to its standard input; `nil` unless that is `TStdio.Pipe`. Close it to end the
    /// input.
    property Stdin: TIOStream read FStdin;
    /// The pipe from its standard output; `nil` unless that is `TStdio.Pipe`.
    property Stdout: TIOStream read FStdout;
    /// The pipe from its standard error; `nil` unless that is `TStdio.Pipe`.
    property Stderr: TIOStream read FStderr;
    /// Waits until the process ends. It does not read the pipes: a child that fills one never ends.
    /// When the wait is canceled or a time limit ends it, the process goes on.
    function Wait: TExitStatus;
    /// Whether the process has ended, without waiting; `Status` is then how.
    function TryWait(out Status: TExitStatus): Boolean;
    /// The end of the process as a future, to wait for with others (`TTask.WaitForAny`).
    function Exited: IFuture<TExitStatus>;
    /// Reads both outputs to their ends and waits for the process, without the standstill of
    /// reading one after the other. Kills the process when an exception ends the wait, as a time
    /// limit does.
    function Communicate: TProcessOutput; overload;
    /// Writes `Input` to the standard input and closes it, meanwhile reads both outputs, and waits
    /// for the process. A process that does not read all of the input is no error. Raises
    /// `EInvalidOperation` when there is input but the standard input is not a `Pipe`.
    function Communicate(const Input: TBytes): TProcessOutput; overload;
    /// Asks the process to end: SIGTERM, on Windows Ctrl+Break. Raises `ENotSupportedException` on
    /// Windows for a child that is not on the console of this program.
    procedure Terminate;
    /// Ends the process at once: SIGKILL, on Windows with the exit code 1. Its own children go on:
    /// see `KillGroup`.
    procedure Kill;
    /// Sends a signal. Raises `ENotSupportedException` on Windows.
    procedure SendSignal(Signal: TSignal); overload;
    /// Sends a signal by its number on this OS. Raises `ENotSupportedException` on Windows.
    procedure SendSignal(Number: Integer); overload;
    /// `Terminate` for the process and its descendants. Raises `EInvalidOperation` without
    /// `NewProcessGroup`.
    procedure TerminateGroup;
    /// `Kill` for the process and its descendants. Raises `EInvalidOperation` without
    /// `NewProcessGroup`. Call it while the process itself still runs: afterwards it does nothing.
    procedure KillGroup;
  end;

  TProcess = class;

  /// The kinds of the namespaces of Linux.
  TNamespace = (Mount, Pid, Uts, Ipc, Network, Cgroup, User);
  TNamespaces = set of TNamespace;

  /// One line of the user or group map of a user namespace: `Count` IDs from `Inside` in the
  /// namespace are those from `Outside` out of it.
  TIdRange = record
    Inside: Cardinal;
    Outside: Cardinal;
    Count: Cardinal;
    class function Create(Inside, Outside: Cardinal; Count: Cardinal = 1): TIdRange; static;
  end;

  /// The capabilities of Linux by the names of the kernel: `NetBindService` is
  /// `CAP_NET_BIND_SERVICE`.
  TLinuxCapability = (
    Chown,
    DacOverride,
    DacReadSearch,
    Fowner,
    Fsetid,
    Kill,
    Setgid,
    Setuid,
    Setpcap,
    LinuxImmutable,
    NetBindService,
    NetBroadcast,
    NetAdmin,
    NetRaw,
    IpcLock,
    IpcOwner,
    SysModule,
    SysRawio,
    SysChroot,
    SysPtrace,
    SysPacct,
    SysAdmin,
    SysBoot,
    SysNice,
    SysResource,
    SysTime,
    SysTtyConfig,
    Mknod,
    Lease,
    AuditWrite,
    AuditControl,
    Setfcap,
    MacOverride,
    MacAdmin,
    Syslog,
    WakeAlarm,
    BlockSuspend,
    AuditRead,
    Perfmon,
    Bpf,
    CheckpointRestore
  );
  TLinuxCapabilities = set of TLinuxCapability;

  /// A program to start, with its arguments, environment and streams. The methods that set
  /// something return the command, so that calls can be chained, and it can start any number of
  /// times. No shell is used: the program gets the arguments as they are, and `*` and `$HOME` mean
  /// nothing.
  ///
  /// `Output` runs it and collects what it writes, `Status` runs it with the streams of this
  /// program, and `Spawn` starts it and goes on. `TTask.WithTimeout` around `Output` or `Status`
  /// sets a time limit, and kills the program after it. In a browser only what the page allows can
  /// start (with the page of `puy build`, this program itself: `CreateSelf`), and on WASI nothing:
  /// a start then raises `ENotSupportedException`.
  ///
  /// ```pascal no-run
  /// uses Puy.Process;
  ///
  /// WriteLn(TCommand.Create('git').Args(['log', '-1']).Output.StdoutText);
  ///
  /// var Status := TCommand.Create('make').Arg('all').Dir('build').Status;
  /// if not Status.Success then
  ///   WriteLn('make: ', Status.ToString);
  /// ```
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
    // Started again as this program: by CreateSelf and CreateRole
    FOwnProgram: Boolean;
    // The role of CreateRole. Not in FEnv, which EnvClear empties: a part without its role would
    // start itself again and again
    FRole: string;
    FNewNamespaces, FEnterNamespaces: TNamespaces;
    FEnterTarget: TProcess;
    FUserMap, FGroupMap: TArray<TIdRange>;
    FCgroup: string;
    FGroups: TArray<Cardinal>;
    FGroupsSet: Boolean;
    FCapabilities: TLinuxCapabilities;
    FCapabilitiesSet: Boolean;
    FNoNewPrivileges: Boolean;
    procedure StartSelf;
    function LinuxStart: TNativeLinuxStart;
    procedure ChangeEnv(const Name, Value: string; Remove: Boolean);
    function CommandLine: string;
    procedure CheckExec;
    function Launch(
      const InIo, OutIo, ErrIo: TStdio;
      const Options: TNativeSpawnOptions
    ): TChildProcess;
    function LaunchSupervised(Pipes, Null: Boolean): TChildProcess;
    function Start(const Operation: string; DefaultOut: TStdio): TChildProcess;
  public
    /// A name without a directory is searched in `PATH` (of the environment of the child), and on
    /// Windows with the extensions of `PATHEXT`; not in the working directory. A program that is
    /// not found raises when it is started. On Windows a batch file is refused.
    constructor Create(const Program_: string);
    /// This program again, with the arguments added to it, both for a built executable and with
    /// `puy run`. Raises `ENotSupportedException` where that is not possible, as in `puy test`.
    constructor CreateSelf;
    /// This program again as a part with a role, which it finds in `TAppWorker.Role` of
    /// `Puy.Workers`. The role stays after `EnvClear`.
    constructor CreateRole(const Role: string; const Args: array of string);
    /// Adds one argument. Spaces and quotes in it need no escape.
    function Arg(const Value: string): TCommand;
    /// Adds arguments.
    function Args(const Values: array of string): TCommand;
    /// Sets a variable in the environment of the child, which otherwise has that of this program.
    function Env(const Name, Value: string): TCommand;
    /// Leaves a variable out of the environment of the child.
    function EnvRemove(const Name: string): TCommand;
    /// Starts from an empty environment, without the changes made so far. `PATH` is empty too, so
    /// give the program with its directory or set it.
    function EnvClear: TCommand;
    /// The working directory of the child. A relative program with a directory starts at it, too.
    function Dir(const Path: string): TCommand;
    /// The standard input. Without a call: that of this program, but nothing to read for `Output`.
    function Stdin(const Io: TStdio): TCommand;
    /// The standard output. Without a call: that of this program, but collected by `Output`.
    function Stdout(const Io: TStdio): TCommand;
    /// The standard error. Without a call: that of this program, but collected by `Output`.
    function Stderr(const Io: TStdio): TCommand;
    /// What `Output` and `Status` write to the standard input. `Spawn` does not use it.
    function Input(const Bytes: TBytes): TCommand; overload;
    /// The same as text, in UTF-8 unless `Encoding` is given.
    function Input(const Text: string; Encoding: TEncoding = nil): TCommand; overload;
    /// Starts the child in a group of its own, so that `TerminateGroup` and `KillGroup` reach its
    /// descendants too. On Unix, Ctrl+C in the terminal then does not reach it, and it stops when
    /// it reads from the terminal.
    function NewProcessGroup(Value: Boolean = True): TCommand;
    /// Kills the child when this program ends, if it still runs.
    ///
    /// - Linux: also when this program is killed (SIGKILL) or crashes. Only the child itself then
    ///   ends; after a normal end, its group too with `NewProcessGroup`.
    /// - Windows: also when this program is killed or crashes, with the descendants of the child.
    /// - macOS and other Unix: only when this program ends by itself, with `Halt` or an exception
    ///   that is not caught included. If it is killed or crashes, the child goes on.
    function KillOnParentExit(Value: Boolean = True): TCommand;
    /// Runs the child as a user, with the groups of that user. Needs the right to change the user,
    /// even to the present one. Raises `ENotSupportedException` at the start on Windows.
    function User(const Name: string): TCommand;
    /// Runs the child with the numbers of a user and a group, and no other groups. Needs the right
    /// to change the user, even to the present one. Raises `ENotSupportedException` at the start on
    /// Windows.
    function UserId(Uid: Cardinal; Gid: Cardinal): TCommand;
    /// Gives the child a listener of this program, which takes it with
    /// `TTcpListener.PassedListeners`. It stays open here: several children with the same one share
    /// its connections. Call it again for another.
    function PassListener(const Listener: TTcpListener): TCommand;
    /// Starts the child in new namespaces (Linux). With `Pid` it is process 1 there: a signal it
    /// does not handle, such as that of `Terminate`, does not end it, but `Kill` does; `/proc`
    /// shows the old numbers until it is mounted again.
    function NewNamespaces(Kinds: TNamespaces): TCommand;
    /// Starts the child in the namespaces of a running process (Linux). Only the namespaces change:
    /// set the user, `Capabilities` and `Cgroup` yourself. With `Mount`, the program is one of the
    /// other side and needs its full path.
    function EnterNamespaces(const Target: TProcess; Kinds: TNamespaces): TCommand;
    /// The user IDs of a new user namespace (Linux). Without a call, 0 in it is the user of this
    /// program. Without privileges only that one can be mapped.
    function UserMap(const Ranges: array of TIdRange): TCommand;
    /// The group IDs of a new user namespace (Linux), as `UserMap`.
    function GroupMap(const Ranges: array of TIdRange): TCommand;
    /// Starts the child in a directory of cgroup v2, which must exist, so that its limits hold from
    /// the first instruction (Linux).
    function Cgroup(const Directory: string): TCommand;
    /// The other groups of the child, in place of those of `User` or none with `UserId` (Linux).
    function Groups(const Ids: array of Cardinal): TCommand;
    /// Leaves the child only these capabilities; no program it starts can get another back (Linux).
    /// Needs `Setpcap`.
    function Capabilities(const Keep: TLinuxCapabilities): TCommand;
    /// Keeps the child and its descendants from gaining rights, as by a setuid program (Linux).
    function NoNewPrivileges(Value: Boolean = True): TCommand;
    /// Starts the command and returns at once. Raises `EInOutError` when it cannot start: with the
    /// kind `ekNotFound` when there is no such program.
    function Spawn: TChildProcess;
    /// Runs the command and returns what it wrote. Raises `ECommandFailed` when it does not end
    /// with the exit code 0; with `Check` `False`, look at `Status` of the result. Kills it when an
    /// exception ends the wait, as a time limit does.
    function Output(Check: Boolean = True): TProcessOutput;
    /// Runs the command with the streams of this program and returns how it ended; an exit code
    /// other than 0 does not raise. Kills it when an exception ends the wait, as a time limit does.
    function Status: TExitStatus;
    /// Puts the command in place of this program, with the same process ID (Unix only). It returns
    /// only by raising an exception when the command cannot start; except on Linux, a failure after
    /// the user was changed ends the program with the exit code 127.
    ///
    /// Nothing of this program runs any more, no `finally` and no `finalization`: clean up before.
    /// Raises `EInvalidOperation` for a setting that only a child can have, such as `Input` or a
    /// `Pipe`.
    procedure Exec;
  end;

  /// A running process found by its ID (`TProcesses.Open`), which this program need not have
  /// started. It does not stand for another process that gets the same ID later; only on macOS, and
  /// on Linux before 5.3, a signal could still reach one that got it at that very moment. For
  /// Linux, macOS and Windows.
  TProcess = class(TRefObject)
  private
    FHandle: TNativeProcess;
    constructor Create(const Handle: TNativeProcess);
    function GetPid: Cardinal;
    function GetStartId: string;
    function GetStartTime: TDateTime;
    function GetParentPid: Cardinal;
    function GetName: string;
  public
    property Pid: Cardinal read GetPid;
    /// Tells this process from others that had or get the same ID. Save it with the ID, and open
    /// with both (`TProcesses.TryOpen`). It is only for comparing: its form is not defined.
    property StartId: string read GetStartId;
    /// When it started, in the local time. To tell processes apart use `StartId`.
    property StartTime: TDateTime read GetStartTime;
    /// 0 when there is none or it cannot be seen. Asked of the OS at each read; raises
    /// `EInOutError` (`ekNotFound`) once the process has ended.
    property ParentPid: Cardinal read GetParentPid;
    /// The name of its executable without the directory, or what the OS keeps of it, which may be
    /// cut short. Asked at each read, as `ParentPid`.
    property Name: string read GetName;
    /// `False` once it has ended, even if its parent has not collected it yet.
    function IsRunning: Boolean;
    /// Waits until it ends. It asks the OS again and again, at most 100 ms apart. Only its parent
    /// can know the exit code.
    procedure Wait;
    /// Sends SIGTERM; nothing once it has ended. Raises `ENotSupportedException` on Windows.
    procedure Terminate;
    /// Ends it at once: SIGKILL, on Windows with the exit code 1. Nothing once it has ended.
    procedure Kill;
    /// Sends a signal; nothing once it has ended. Raises `ENotSupportedException` on Windows.
    procedure SendSignal(Signal: TSignal); overload;
    procedure SendSignal(Number: Integer); overload;
  end;

  /// Finds processes by their ID, and sets how this program treats processes it has not started.
  TProcesses = class abstract
  private
    class function GetReapOrphans: Boolean; static;
    class procedure SetReapOrphans(Value: Boolean); static;
  public
    /// The running process with this ID. Raises `EInOutError` (`ekNotFound`) when there is none.
    class function Open(Pid: Int64): TProcess; static;
    /// `Open` that returns `False`, with `nil`, when there is no such process. Another failure, as
    /// for want of permission, raises.
    class function TryOpen(Pid: Int64; out Process: TProcess): Boolean; overload; static;
    /// Opens the process only if it is the one that had `StartId`, not another that has got its ID
    /// since, even after a restart of the machine.
    class function TryOpen(
      Pid: Int64;
      const StartId: string;
      out Process: TProcess
    ): Boolean; overload; static;
    /// Sends a signal to a process group of Unix: for a child with `NewProcessGroup` its number is
    /// the `Pid`. Raises `ENotSupportedException` on Windows.
    class procedure SignalGroup(GroupId: Int64; Signal: TSignal); overload; static;
    class procedure SignalGroup(GroupId: Int64; Number: Integer); overload; static;
    /// Makes this process the parent of its descendants whose own parent ends, as process 1 is, and
    /// sets `ReapOrphans` (Linux). It cannot be undone.
    class procedure BecomeSubreaper; static;
    /// Whether to collect ended processes that `TCommand` did not start, which would stay as
    /// zombies; `False` at first. For a program that is process 1, as in a container.
    class property ReapOrphans: Boolean read GetReapOrphans write SetReapOrphans;
  end;

  /// When a `TSupervisor` starts a child again after it ended: always, unless its exit code was 0,
  /// or never.
  TRestartPolicy = (Always, OnFailure, Never);
  /// What a `TSupervisor` does with the output of a child.
  ///
  /// - `Prefixed`: writes its lines to the output of this program, each after the name of the
  ///   child.
  /// - `Inherit`: leaves the streams as the command sets them.
  /// - `Null`: drops it.
  /// - `Callback`: gives its lines to `OnLine`.
  TChildOutput = (Prefixed, Inherit, Null, Callback);
  /// What a child of a `TSupervisor` is doing.
  ///
  /// - `Starting`: it runs, but for less than `StartSeconds`. `Running`: for longer.
  /// - `Backoff`: it ended, and waits to be started again.
  /// - `Stopping`, `Stopped`: the supervisor ends it, or has ended or not yet started it.
  /// - `Exited`: it ended and is not to be started again.
  /// - `Fatal`: it ended too often, or could not start, and was given up.
  TChildState = (Starting, Running, Backoff, Stopping, Stopped, Exited, Fatal);

  /// A child of a `TSupervisor`. `Create` fills in the defaults.
  TSupervisedChild = record
    Name: string;
    /// A stream that is a `Pipe` becomes `Null` and `Input` is not used, as nobody could read or
    /// write. The ends of `TStdio.FromStream` and `FromChild` are gone after the first start, so a
    /// new start fails.
    Command: TCommand;
    /// `Always` at first.
    Restart: TRestartPolicy;
    /// How many milliseconds it has to end after SIGTERM before it is killed; 10000 at first.
    StopTimeout: Integer;
    /// How many **milliseconds** it must run to count as started; 1000 at first. After ending
    /// sooner it waits longer for each new start.
    StartSeconds: Integer;
    /// `Prefixed` at first.
    Output: TChildOutput;
    /// For `Callback`: called with the name of the child, whether the line is from the standard
    /// error, and the line. An exception in it ends `Run`.
    OnLine: TProc<string, Boolean, string>;
    class function Create(const Name: string; const Command: TCommand): TSupervisedChild; static;
    /// This program again as a part with a role, as `TCommand.CreateRole`.
    class function CreateRole(const Name, Role: string): TSupervisedChild; overload; static;
    class function CreateRole(
      const Name, Role: string;
      const Args: array of string
    ): TSupervisedChild; overload; static;
  end;

  /// What `TSupervisor.Status` tells of a child.
  TChildInfo = record
    Name: string;
    State: TChildState;
    /// The ID of the last process; 0 before the first start.
    Pid: Cardinal;
    /// How often it was started again since `Run` began.
    Restarts: Integer;
    /// How it last ended.
    LastExit: TExitStatus;
    /// Since when it is in this state, in the local time; 0 before `Run`.
    Since: TDateTime;
  end;

  /// Raised by `TSupervisor.Run` when no child is left to run and at least one was given up. The
  /// message names those and why.
  ESupervisorError = class(Exception);

  /// Internal to the standard library.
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

  /// Starts a group of processes, starts again those that end, and stops them all together: for the
  /// entry of a container, or a program made of several processes. It belongs to the isolate that
  /// made it.
  ///
  /// ```pascal no-run
  /// uses Puy.Process;
  ///
  /// var Supervisor := TSupervisor.Create;
  /// Supervisor.Add(TSupervisedChild.Create('web', TCommand.Create('/app/web')));
  /// Supervisor.Add(TSupervisedChild.Create('worker', TCommand.Create('/app/worker')));
  /// Supervisor.Run; // until SIGINT, SIGTERM or Stop
  /// ```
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
    /// Adds a child, to be started after those added before. Each has its own group and is killed
    /// with this program (`KillOnParentExit`). Raises `EArgumentException` for a name that is there
    /// already, and `EInvalidOperation` during `Run`.
    procedure Add(const Child: TSupervisedChild);
    /// Starts the children and waits. Returns when `Stop` or a signal ends it (`HandleSignals`), or
    /// when every child has ended for good; the children are then stopped, the last one first.
    /// Raises `ESupervisorError` when all have ended and one was given up.
    procedure Run;
    /// Tells `Run` to stop the children and return, and does not wait for it. Call it from another
    /// task.
    procedure Stop;
    /// Stops a child and starts it again, or starts one that has ended or was given up. Does not
    /// wait. It does not count towards `MaxRestarts`.
    procedure Restart(const Name: string);
    /// Sends a signal to a child. Raises `EInvalidOperation` when it does not run.
    procedure Signal(const Name: string; Signal: TSignal);
    /// Kills a child with its descendants without waiting for `StopTimeout`. It is then treated as
    /// one that crashed.
    procedure Kill(const Name: string);
    /// The children in the order they were added.
    function Status: TArray<TChildInfo>;
    /// How often a child may need a new start within `RestartPeriod`; 5 at first. One more, and it
    /// is given up (`Fatal`).
    property MaxRestarts: Integer read FMaxRestarts write SetMaxRestarts;
    /// In milliseconds; 60000 at first. With 0 there is no limit to the restarts, unless
    /// `MaxRestarts` is 0.
    property RestartPeriod: Integer read FRestartPeriod write SetRestartPeriod;
    /// How many milliseconds to wait before the first new start; 1000 at first. The wait doubles
    /// while the child keeps ending early.
    property BackoffInitial: Integer read FBackoffInitial write SetBackoffInitial;
    /// The longest wait before a new start, in milliseconds; 30000 at first.
    property BackoffMax: Integer read FBackoffMax write SetBackoffMax;
    /// Whether `Run` stops the children and returns at SIGINT and SIGTERM; `True` at first. SIGHUP
    /// is then ignored.
    property HandleSignals: Boolean read FHandleSignals write FHandleSignals;
  end;

// The environment variables that give a part of the program its role and the way back to the
// part that started it (Puy.Workers). Internal to the runtime and not part of the API: a child
// started by TCommand never inherits them, and only TAppWorker and TSupervisedChild.CreateRole
// set them.
const
  /// Internal to the standard library, as the three after it.
  AppRoleVar = 'PUY_APP_ROLE';
  AppParentVar = 'PUY_APP_PARENT';
  AppTokenVar = 'PUY_APP_TOKEN';
  // The mount namespace of the program that gave the role, for TContainer.SwitchRoot
  // (Puy.Containers)
  AppMountsVar = 'PUY_APP_MOUNTS';

// The command that starts this program again as a part with Role, Args as its parameters, or
// EArgumentException naming Operation when Role is not a role name. Not part of the API.
/// Internal to the standard library.
function AppRoleCommand(
  const Role: string;
  const Args: array of string;
  const Operation: string
): TCommand;

implementation

uses
  Puy.Runtime,
  Puy.Time,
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
procedure TCommand.StartSelf;
begin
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
  FOwnProgram := True;
end;

constructor TCommand.CreateSelf;
begin
  inherited Create;
  StartSelf;
end;

// The longest role name, in characters.
const
  AppRoleMaxLength = 64;

procedure CheckRole(const Role, Operation: string);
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
end;

constructor TCommand.CreateRole(const Role: string; const Args: array of string);
begin
  inherited Create;
  CheckRole(Role, 'TCommand.CreateRole');
  StartSelf;
  FRole := Role;
  Self.Args(Args);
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

class function TIdRange.Create(Inside, Outside, Count: Cardinal): TIdRange;
begin
  Result := Default(TIdRange);
  Result.Inside := Inside;
  Result.Outside := Outside;
  Result.Count := Count;
end;

function TCommand.NewNamespaces(Kinds: TNamespaces): TCommand;
begin
  FNewNamespaces := Kinds;
  Result := Self;
end;

function TCommand.EnterNamespaces(const Target: TProcess; Kinds: TNamespaces): TCommand;
begin
  if Target = nil then
    raise EArgumentException.Create('TCommand.EnterNamespaces: the process is nil');
  FEnterTarget := Target;
  FEnterNamespaces := Kinds;
  Result := Self;
end;

// A copy of Ranges, checked for Operation.
function CheckedRanges(const Ranges: array of TIdRange; const Operation: string): TArray<TIdRange>;
begin
  if Length(Ranges) = 0 then
    raise EArgumentException.Create(Operation + ': there is no range');
  SetLength(Result, Length(Ranges));
  for var I := 0 to High(Ranges) do
  begin
    if Ranges[I].Count = 0 then
      raise EArgumentException.Create(Operation + ': the count of a range is 0');
    Result[I] := Ranges[I];
  end;
end;

function TCommand.UserMap(const Ranges: array of TIdRange): TCommand;
begin
  FUserMap := CheckedRanges(Ranges, 'TCommand.UserMap');
  Result := Self;
end;

function TCommand.GroupMap(const Ranges: array of TIdRange): TCommand;
begin
  FGroupMap := CheckedRanges(Ranges, 'TCommand.GroupMap');
  Result := Self;
end;

function TCommand.Cgroup(const Directory: string): TCommand;
begin
  CheckText(Directory, 'TCommand.Cgroup', 'path', False);
  FCgroup := Directory;
  Result := Self;
end;

function TCommand.Groups(const Ids: array of Cardinal): TCommand;
begin
  SetLength(FGroups, Length(Ids));
  for var I := 0 to High(Ids) do
    FGroups[I] := Ids[I];
  FGroupsSet := True;
  Result := Self;
end;

function TCommand.Capabilities(const Keep: TLinuxCapabilities): TCommand;
begin
  FCapabilities := Keep;
  FCapabilitiesSet := True;
  Result := Self;
end;

function TCommand.NoNewPrivileges(Value: Boolean): TCommand;
begin
  FNoNewPrivileges := Value;
  Result := Self;
end;

// What the child starts with that only Linux has, or nil without any of it.
function TCommand.LinuxStart: TNativeLinuxStart;
begin
  if (FNewNamespaces = []) and (FEnterNamespaces = []) and (Length(FUserMap) = 0) and
      (Length(FGroupMap) = 0) and
      (FCgroup = '') and
      not (FGroupsSet or FCapabilitiesSet or FNoNewPrivileges) then
    Exit(nil);
  var Refused := 'cannot start `' + FProgram + '`: ';
  if FNewNamespaces * FEnterNamespaces <> [] then
    raise EArgumentException.Create(
      Refused + 'the same kind of namespace is both created and entered'
    );
  if ((Length(FUserMap) > 0) or (Length(FGroupMap) > 0)) and
      not (TNamespace.User in FNewNamespaces) then
    raise EArgumentException.Create(Refused + 'the maps need a new user namespace');
  // The search of PATH and the working directory would be those of the namespace left behind
  if (TNamespace.Mount in FEnterNamespaces) and (Copy(FProgram, 1, 1) <> '/') then
    raise EArgumentException.Create(
      Refused + 'a program in the mount namespace of a process needs an absolute path'
    );
  if (TNamespace.Mount in FEnterNamespaces) and (FDir <> '') and (Copy(FDir, 1, 1) <> '/') then
    raise EArgumentException.Create(
      Refused + 'a working directory in the mount namespace of a process needs an absolute path'
    );
  Result := NewLinuxStart;
  for var Kind in FNewNamespaces do
    Result.CreateNamespace(Ord(Kind));
  if FEnterNamespaces <> [] then
  begin
    var Kinds: TArray<Integer> := [];
    for var Kind in FEnterNamespaces do
      Kinds := Kinds + [Ord(Kind)];
    Result.EnterNamespaces(FProgram, FEnterTarget.FHandle, Kinds);
  end;
  for var Range in FUserMap do
    Result.AddUserRange(Range.Inside, Range.Outside, Range.Count);
  for var Range in FGroupMap do
    Result.AddGroupRange(Range.Inside, Range.Outside, Range.Count);
  if FCgroup <> '' then
    Result.SetCgroup(FCgroup);
  if FGroupsSet then
    Result.SetGroups(FGroups);
  if FCapabilitiesSet then
  begin
    var Bits: UInt64 := 0;
    for var Capability in FCapabilities do
      Bits := Bits or (UInt64(1) shl Ord(Capability));
    Result.SetCapabilities(Bits);
  end;
  if FNoNewPrivileges then
    Result.SetNoNewPrivileges;
  if FOwnProgram then
    Result.SetOwnProgram;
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
// that a child does not take the role its parent was started with; Env, and last Role (CreateRole)
// unless it is empty, set it again. Mounts is the mount namespace that goes with the role ('':
// none).
function ChildEnv(
  const Changes: array of TNativeEnvChange;
  const Role, Mounts: string
): TArray<TNativeEnvChange>;
  procedure Add(const Name, Value: string);
  begin
    var Change := Default(TNativeEnvChange);
    Change.Name := Name;
    Change.Value := Value;
    Result := Result + [Change];
  end;

begin
  var Names: TArray<string> := [AppRoleVar, AppParentVar, AppTokenVar, AppMountsVar];
  SetLength(Result, Length(Names) + Length(Changes));
  for var I := 0 to High(Names) do
  begin
    Result[I].Name := Names[I];
    Result[I].Value := '';
    Result[I].Remove := True;
  end;
  for var I := 0 to High(Changes) do
    Result[Length(Names) + I] := Changes[I];
  if Role <> '' then
  begin
    Add(AppRoleVar, Role);
    if Mounts <> '' then
      Add(AppMountsVar, Mounts);
  end;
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
    var Linux := LinuxStart;
    var Mounts := '';
    if FRole <> '' then
      Mounts := MountNamespace;
    var InHandle := HandOver(InStream, FProgram);
    var OutHandle := HandOver(OutStream, FProgram);
    var ErrHandle := HandOver(ErrStream, FProgram);
    Result := TChildProcess.Create(
      SpawnChild(
        FProgram,
        FArgs,
        ChildEnv(FEnv, FRole, Mounts),
        FClearEnv,
        FDir,
        [NativeStdio(InIo), NativeStdio(OutIo), NativeStdio(ErrIo)],
        InHandle,
        OutHandle,
        ErrHandle,
        Options,
        Listeners,
        Linux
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

// Refuses for Exec the settings that only a child can have.
procedure TCommand.CheckExec;
  procedure Refuse(IsSet: Boolean; const Setting: string);
  begin
    if IsSet then
      raise EInvalidOperation.Create('TCommand.Exec: ' + Setting + ' is only for a child');
  end;

  procedure CheckIo(const Io: TStdio; const Stream: string);
  begin
    if not (Io.FMode in [StdioInherit, StdioNull, StdioFile]) then
      raise EInvalidOperation.Create(
        'TCommand.Exec: the standard ' + Stream + ' is not Inherit, Null or FromFile'
      );
  end;

begin
  Refuse(FHasInput, 'Input');
  Refuse(FOptions.NewProcessGroup, 'NewProcessGroup');
  Refuse(FOptions.KillOnParentExit, 'KillOnParentExit');
  Refuse(Length(FListeners) > 0, 'PassListener');
  Refuse(FNewNamespaces <> [], 'NewNamespaces');
  Refuse(FEnterNamespaces <> [], 'EnterNamespaces');
  Refuse(Length(FUserMap) > 0, 'UserMap');
  Refuse(Length(FGroupMap) > 0, 'GroupMap');
  Refuse(FCgroup <> '', 'Cgroup');
  CheckIo(FStdin, 'input');
  CheckIo(FStdout, 'output');
  CheckIo(FStderr, 'error');
end;

procedure TCommand.Exec;
begin
  CheckExec;
  // The buffer is gone with this program. ErrOutput has none
  Flush(Output);
  ExecProgram(
    FProgram,
    FArgs,
    // This process stays, and so does the one that started it
    ChildEnv(FEnv, FRole, GetEnvironmentVariable(AppMountsVar)),
    FClearEnv,
    FDir,
    [NativeStdio(FStdin), NativeStdio(FStdout), NativeStdio(FStderr)],
    FOptions,
    LinuxStart
  );
end;

{ TProcess }

constructor TProcess.Create(const Handle: TNativeProcess);
begin
  inherited Create;
  FHandle := Handle;
end;

function TProcess.GetPid: Cardinal;
begin
  Result := FHandle.Pid;
end;

function TProcess.GetStartId: string;
begin
  Result := FHandle.StartId;
end;

function TProcess.GetStartTime: TDateTime;
begin
  Result := TInstant.FromUnixNanos(FHandle.Started).ToLocal;
end;

function TProcess.GetParentPid: Cardinal;
begin
  Result := FHandle.ParentPid;
end;

function TProcess.GetName: string;
begin
  Result := FHandle.Name;
end;

function TProcess.IsRunning: Boolean;
begin
  Result := FHandle.IsRunning;
end;

procedure TProcess.Wait;
const
  FirstDelay = 5;
  LastDelay = 100;
begin
  // Only the parent of a process is told of its end, so this looks again and again.
  var Delay := FirstDelay;
  while IsRunning do
  begin
    Sleep(Delay);
    Delay := Delay * 2;
    if Delay > LastDelay then
      Delay := LastDelay;
  end;
end;

procedure TProcess.Terminate;
begin
  FHandle.Terminate;
end;

procedure TProcess.Kill;
begin
  FHandle.Kill;
end;

procedure TProcess.SendSignal(Signal: TSignal);
begin
  FHandle.SendSignal(Ord(Signal), True);
end;

procedure TProcess.SendSignal(Number: Integer);
begin
  FHandle.SendSignal(Number, False);
end;

{ TProcesses }

class function TProcesses.Open(Pid: Int64): TProcess;
begin
  Result := TProcess.Create(OpenProcess('Open', Pid, True));
end;

class function TProcesses.TryOpen(Pid: Int64; out Process: TProcess): Boolean;
begin
  Process := nil;
  var Handle := OpenProcess('TryOpen', Pid, False);
  Result := Handle <> nil;
  if Result then
    Process := TProcess.Create(Handle);
end;

class function TProcesses.TryOpen(
  Pid: Int64;
  const StartId: string;
  out Process: TProcess
): Boolean;
begin
  Result := TryOpen(Pid, Process) and (Process.StartId = StartId);
  if not Result then
    Process := nil;
end;

class procedure TProcesses.SignalGroup(GroupId: Int64; Signal: TSignal);
begin
  SignalProcessGroup(GroupId, Ord(Signal), True);
end;

class procedure TProcesses.SignalGroup(GroupId: Int64; Number: Integer);
begin
  SignalProcessGroup(GroupId, Number, False);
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

function AppRoleCommand(
  const Role: string;
  const Args: array of string;
  const Operation: string
): TCommand;
begin
  CheckRole(Role, Operation);
  Result := TCommand.CreateRole(Role, Args);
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
