unit Puy.IO;

// The common base of non-seekable streams that can wait for I/O, and what TPoll
// (Puy.IO.Poll) waits on.
// See docs/spec/stdlib/Puy.IO/README.md.

interface

uses
  Puy.IO.Native,
  Puy.IO.OSHandle,
  System.Classes,
  System.SysUtils;

type
  TPollEvent = (Read, Write);
  TPollEvents = set of TPollEvent;
  TPollSource = Puy.IO.Native.TPollSource;
  TOSHandle = Puy.IO.OSHandle.TOSHandle;

  IPollable = interface
    function PollSource: TPollSource;
    function PollPending(Events: TPollEvents): TPollEvents;
  end;

  TIOStream = class(TStream, IPollable)
  private
    FReadTimeout: Integer;
    FWriteTimeout: Integer;
    FClosed: Boolean;
    FBroken: Boolean;
    function GetReadTimeout: Integer;
    function GetWriteTimeout: Integer;
    procedure SetReadTimeout(Value: Integer);
    procedure SetWriteTimeout(Value: Integer);
  protected
    constructor Create;
    procedure CheckUsable;
    procedure MarkBroken;
    property Broken: Boolean read FBroken;
    property CloseWriteTimeout: Integer read FWriteTimeout;
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; virtual; abstract;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; virtual; abstract;
    procedure CloseCore; virtual;
    function PollSourceCore: TPollSource; virtual;
    function OSHandleCore(Detach: Boolean): TOSHandle; virtual;
    function GetCanSeek: Boolean; override;
    procedure SetSize(const NewSize: Int64); override;
  public
    destructor Destroy; override;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
    function PollSource: TPollSource;
    function PollPending(Events: TPollEvents): TPollEvents; virtual;
    function OSHandle: TOSHandle;
    function DetachOSHandle: TOSHandle;
    property ReadTimeout: Integer read GetReadTimeout write SetReadTimeout;
    property WriteTimeout: Integer read GetWriteTimeout write SetWriteTimeout;
  end;

  // What makes a connection (docs/spec/stdlib/Puy.Net.Transport/README.md). Declared here so
  // that the units of the concrete transports implement it below Puy.Net.Transport.
  IStreamDialer = interface
    function Dial(Timeout: Integer = -1): TIOStream;
    function Address: string;
  end;

  // What accepts connections (docs/spec/stdlib/Puy.Net.Transport/README.md).
  IStreamListener = interface
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    procedure Close;
    function Address: string;
  end;

implementation

uses
  Puy.Tasks;

constructor TIOStream.Create;
begin
  inherited Create;
  FReadTimeout := -1;
  FWriteTimeout := -1;
end;

destructor TIOStream.Destroy;
begin
  Close;
  inherited Destroy;
end;

procedure TIOStream.CheckUsable;
begin
  if FClosed then
    raise EStreamError.Create('the stream is closed');
  if FBroken then
    raise EStreamError.Create('the stream is broken: an operation on it was abandoned');
end;

procedure TIOStream.MarkBroken;
begin
  FBroken := True;
end;

function TIOStream.GetReadTimeout: Integer;
begin
  CheckUsable;
  Result := FReadTimeout;
end;

function TIOStream.GetWriteTimeout: Integer;
begin
  CheckUsable;
  Result := FWriteTimeout;
end;

procedure TIOStream.SetReadTimeout(Value: Integer);
begin
  CheckUsable;
  if Value < -1 then
    raise EArgumentOutOfRangeException.Create(
      'TIOStream.ReadTimeout: the timeout must be -1 or more'
    );
  FReadTimeout := Value;
end;

procedure TIOStream.SetWriteTimeout(Value: Integer);
begin
  CheckUsable;
  if Value < -1 then
    raise EArgumentOutOfRangeException.Create(
      'TIOStream.WriteTimeout: the timeout must be -1 or more'
    );
  FWriteTimeout := Value;
end;

function TIOStream.GetCanSeek: Boolean;
begin
  CheckUsable;
  Result := False;
end;

function TIOStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  CheckUsable;
  raise EStreamError.Create('the stream cannot seek');
end;

procedure TIOStream.SetSize(const NewSize: Int64);
begin
  CheckUsable;
  inherited SetSize(NewSize);
end;

function TIOStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckUsable;
  CheckBufferRange(Buffer, Offset, Count);
  if FReadTimeout = -1 then
    Exit(ReadCore(Buffer, Offset, Count));

  // An anonymous method cannot capture the var parameter itself.
  var Part := Buffer;
  Result := TTask.WithTimeout<Integer>(
    Cardinal(FReadTimeout),
    function: Integer
    begin
      Result := ReadCore(Part, Offset, Count);
    end
  );
  Buffer := Part;
end;

function TIOStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckUsable;
  CheckBufferRange(Buffer, Offset, Count);
  try
    if FWriteTimeout = -1 then
      Exit(WriteCore(Buffer, Offset, Count));
    Result := TTask.WithTimeout<Integer>(
      Cardinal(FWriteTimeout),
      function: Integer
      begin
        Result := WriteCore(Buffer, Offset, Count);
      end
    );
  except
    on E: Exception do
    begin
      if (E is ETimeoutError) or (E is ECanceledError) or (E is EInterrupted) then
        MarkBroken;
      raise;
    end;
  end;
end;

procedure TIOStream.CloseCore;
begin
end;

function TIOStream.PollSourceCore: TPollSource;
begin
  raise ENotSupportedException.Create('the stream cannot be polled');
end;

function TIOStream.PollSource: TPollSource;
begin
  CheckUsable;
  Result := PollSourceCore;
end;

function TIOStream.PollPending(Events: TPollEvents): TPollEvents;
begin
  CheckUsable;
  Result := [];
end;

function TIOStream.OSHandleCore(Detach: Boolean): TOSHandle;
begin
  raise ENotSupportedException.Create('the stream has no OS handle');
end;

function TIOStream.OSHandle: TOSHandle;
begin
  CheckUsable;
  Result := OSHandleCore(False);
end;

function TIOStream.DetachOSHandle: TOSHandle;
begin
  CheckUsable;
  Result := OSHandleCore(True);
  Close;
end;

procedure TIOStream.Close;
begin
  if FClosed then
    Exit;
  FClosed := True;
  CloseCore;
end;

end.
