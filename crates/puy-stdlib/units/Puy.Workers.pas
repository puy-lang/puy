unit Puy.Workers;

// TAppWorker: starting another part of the same program with a role, connected to the part that
// started it by a message connection (Puy.IO.Messages). On native targets the part is a child
// process of the same program that connects back over a named pipe.
// See docs/spec/stdlib/Puy.Workers/README.md.

interface

uses
  Puy.IO.Messages,
  Puy.IO.Pipes,
  Puy.Process,
  System.SysUtils;

type
  TAppWorker = class(TRefObject)
  private
    FRole: string;
    FProcess: TChildProcess;
    // Where the part connects back; nil once the connection is made or cannot be
    FListener: TNamedPipeListener;
    // What the part sends first, to show it is the one started
    FToken: string;
    FConnection: IMessageConnection;
    // The connection whose first message AcceptPart is reading (nil between connections)
    FChecking: IMessageConnection;
    // Why the connection cannot be made ('' while it can)
    FFailure: string;
    function AcceptPart: IMessageConnection;
    function GetConnection: IMessageConnection;
    function GetExitCode: Integer;
    procedure CloseListener;
    procedure DropChecking;
  public
    destructor Destroy; override;
    class function Start(const Role: string): TAppWorker; overload; static;
    class function Start(const Role: string; const Args: array of string): TAppWorker; overload;
        static;
    class function Role: string; static;
    class function Parent: IMessageConnection; static;
    procedure Wait;
    procedure Terminate;
    property Connection: IMessageConnection read GetConnection;
    property ExitCode: Integer read GetExitCode;
  end;

implementation

uses
  Puy.Crypto,
  Puy.IO,
  Puy.Tasks,
  System.Classes;

const
  // The random bytes in the name of the pipe and in the token.
  PipeNameBytes = 16;
  TokenBytes = 32;
  // How long Connection still waits for the part's connection after the part ended, in
  // milliseconds: a part that connected and ended at once is not taken for one that never
  // connected.
  EndedConnectGrace = 1000;
  // How long a connection may take to send the token, in milliseconds: one that sends nothing
  // does not keep the part's connection waiting behind it.
  TokenTimeout = 2000;

var
  // The connection of this part to the part that started it, once made
  ParentConnection: IMessageConnection;

function ExitCodeOf(const Status: TExitStatus): Integer;
begin
  if Status.Kind = TExitKind.Signaled then
    Result := 128 + Status.SignalNumber
  else
    Result := Integer(Status.Code);
end;

function SameBytes(const A, B: TBytes): Boolean;
begin
  if Length(A) <> Length(B) then
    Exit(False);
  for var I := 0 to High(A) do
    if A[I] <> B[I] then
      Exit(False);
  Result := True;
end;

{ TAppWorker }

destructor TAppWorker.Destroy;
begin
  CloseListener;
  inherited;
end;

procedure TAppWorker.CloseListener;
begin
  if FListener <> nil then
  begin
    FListener.Close;
    FListener := nil;
  end;
end;

class function TAppWorker.Start(const Role: string): TAppWorker;
begin
  Result := Start(Role, []);
end;

class function TAppWorker.Start(const Role: string; const Args: array of string): TAppWorker;
begin
  var Command := AppRoleCommand(Role, Args, 'TAppWorker.Start');
  var PipeName := 'puy-app-' + TCryptoRandom.Token(PipeNameBytes);
  var Listener := TNamedPipeListener.Listen(PipeName);
  try
    var Token := TCryptoRandom.Token(TokenBytes);
    Command.Env(AppParentVar, PipeName).Env(AppTokenVar, Token).KillOnParentExit;
    var Process := Command.Spawn;
    Result := TAppWorker.Create;
    Result.FRole := Role;
    Result.FProcess := Process;
    Result.FListener := Listener;
    Result.FToken := Token;
  except
    Listener.Close;
    raise;
  end;
end;

class function TAppWorker.Role: string;
begin
  Result := GetEnvironmentVariable(AppRoleVar);
end;

class function TAppWorker.Parent: IMessageConnection;
begin
  if ParentConnection = nil then
  begin
    var Name := GetEnvironmentVariable(AppParentVar);
    if Name = '' then
      Exit(nil);
    var Connection := TMessageStream.Create(TNamedPipe.Connect(Name));
    Connection.SendMessage(TEncoding.UTF8.GetBytes(GetEnvironmentVariable(AppTokenVar)));
    ParentConnection := Connection;
  end;
  Result := ParentConnection;
end;

// Accepts connections until one sends the token within TokenTimeout: the connection of the
// part. A connection that does not is closed, whatever it sends.
function TAppWorker.AcceptPart: IMessageConnection;
begin
  Result := nil;
  var Expected := TEncoding.UTF8.GetBytes(FToken);
  repeat
    var Client := FListener.Accept;
    Client.ReadTimeout := TokenTimeout;
    var Connection := TMessageStream.Create(Client);
    FChecking := Connection;
    try
      var Data: TBytes := nil;
      if Connection.ReceiveMessage(Data) and SameBytes(Data, Expected) then
      begin
        Client.ReadTimeout := -1;
        FChecking := nil;
        Exit(Connection);
      end;
    except
      on EStreamError do
      begin
      end;
      on EInOutError do
      begin
      end;
      on ETimeoutError do
      begin
      end;
    end;
    DropChecking;
  until False;
end;

// Closes the connection whose first message was being read.
procedure TAppWorker.DropChecking;
begin
  if FChecking <> nil then
  begin
    FChecking.Close;
    FChecking := nil;
  end;
end;

// Cancels Task and waits for it to end, so that its exception is taken.
procedure CancelAndWait(const Task: ITask);
begin
  Task.Cancel;
  try
    Task.Wait;
  except
  end;
end;

function TAppWorker.GetConnection: IMessageConnection;
begin
  if FConnection <> nil then
    Exit(FConnection);
  if FFailure <> '' then
    raise EInOutError.Create(FFailure);
  var Self_ := Self;
  var Accepting := TTask.Future<IMessageConnection>(
    function: IMessageConnection
    begin
      Result := Self_.AcceptPart;
    end
  );
  var Exited := FProcess.Exited;
  try
    // When the part ended, still take the connection it made before.
    if (TTask.WaitForAny([Accepting, Exited]) = 1) and
        (TTask.Select([Accepting, TTask.After(EndedConnectGrace)]) <> 0) then
    begin
      CancelAndWait(Accepting);
      // A failure of the listener itself is raised by Value below.
      if Accepting.Status = TTaskStatus.Canceled then
      begin
        DropChecking;
        CloseListener;
        FFailure := 'TAppWorker.Connection: the worker `' + FRole +
            '` ended without connecting (exit code ' + IntToStr(ExitCodeOf(Exited.Value)) + ')';
        raise EInOutError.Create(FFailure);
      end;
    end;
  except
    // Canceled while waiting: the part can still connect for the next Connection, unless the
    // wait was canceled while a connection sent its first message. A connection already
    // accepted is kept. The task may have ended by itself, its time limit being this one's:
    // its exception is taken all the same.
    CancelAndWait(Accepting);
    if Accepting.Status = TTaskStatus.Completed then
    begin
      FConnection := Accepting.Value;
      CloseListener;
    end
    else if FChecking <> nil then
    begin
      DropChecking;
      CloseListener;
      FFailure := 'TAppWorker.Connection: the wait for the worker `' + FRole +
          '` was canceled while a connection was being checked';
    end;
    raise;
  end;
  FConnection := Accepting.Value;
  CloseListener;
  Result := FConnection;
end;

procedure TAppWorker.Wait;
begin
  FProcess.Wait;
end;

procedure TAppWorker.Terminate;
begin
  // Does nothing once the worker ended.
  FProcess.Kill;
end;

function TAppWorker.GetExitCode: Integer;
begin
  var Status: TExitStatus;
  if not FProcess.TryWait(Status) then
    raise EInvalidOperation.Create('TAppWorker.ExitCode: the worker `' + FRole + '` has not ended');
  Result := ExitCodeOf(Status);
end;

end.
