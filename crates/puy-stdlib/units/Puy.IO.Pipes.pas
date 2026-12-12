unit Puy.IO.Pipes;

// Anonymous pipes, named pipes and FIFOs, with a reference-counted stream for each end.
// See docs/spec/stdlib/Puy.IO.Pipes/README.md.

interface

uses
  Puy.IO,
  Puy.IO.Pipes.Native,
  System.Classes,
  System.SysUtils;

type
  TPipeReader = class(TIOStream)
  private
    FHandle: TPipeHandle;
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure CloseCore; override;
    function PollSourceCore: TPollSource; override;
    function OSHandleCore(Detach: Boolean): TOSHandle; override;
  public
    constructor Create(const Handle: TPipeHandle);
  end;

  TPipeWriter = class(TIOStream)
  private
    FHandle: TPipeHandle;
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure CloseCore; override;
    function PollSourceCore: TPollSource; override;
    function OSHandleCore(Detach: Boolean): TOSHandle; override;
  public
    constructor Create(const Handle: TPipeHandle);
  end;

  TPipe = record
    class procedure Create(out Reader: TPipeReader; out Writer: TPipeWriter); static;
  end;

{$I Puy.IO.Pipes/TNamedPipe.Interface.inc}
{$I Puy.IO.Pipes/TFifo.Interface.inc}

implementation

uses
  Puy.Tasks;

// The pause before the first retry of a pipe that is busy or a FIFO without a reader,
// doubled up to RetryMaxDelay.
const
  RetryFirstDelay = 1;
  RetryMaxDelay = 64;

function NextRetryDelay(Delay: Integer): Integer;
begin
  Result := Delay * 2;
  if Result > RetryMaxDelay then
    Result := RetryMaxDelay;
end;

function ReadHandle(Handle: TPipeHandle; var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Count = 0 then
    Exit(0);
  var Part: TBytes;
  try
    Part := Handle.Read(Count);
  except
    on E: EPipeHandleClosed do
      raise EStreamError.Create(E.Message);
  end;
  Result := Length(Part);
  if Result > Count then
    raise EInOutError.Create('cannot read from pipe: the host returned too many bytes');
  BytesCopy(Buffer, Offset, Part, 0, Result);
end;

function WriteHandle(Handle: TPipeHandle; const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Count <> 0 then
    try
      Handle.Write(Buffer, Offset, Count);
    except
      on E: EPipeHandleClosed do
        raise EStreamError.Create(E.Message);
    end;
  Result := Count;
end;

procedure CloseHandle(var Handle: TPipeHandle);
begin
  if Handle <> nil then
  begin
    Handle.Close;
    Handle := nil;
  end;
end;

class procedure TPipe.Create(out Reader: TPipeReader; out Writer: TPipeWriter);
begin
  var Handles := OpenPipe;
  var ReadEnd := TPipeReader.Create(Handles.TakeReader);
  Writer := TPipeWriter.Create(Handles.TakeWriter);
  Reader := ReadEnd;
end;

constructor TPipeReader.Create(const Handle: TPipeHandle);
begin
  inherited Create;
  FHandle := Handle;
end;

function TPipeReader.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := ReadHandle(FHandle, Buffer, Offset, Count);
end;

function TPipeReader.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the read end of a pipe cannot be written');
end;

procedure TPipeReader.CloseCore;
begin
  CloseHandle(FHandle);
end;

function TPipeReader.PollSourceCore: TPollSource;
begin
  Result := FHandle.PollSource;
end;

function TPipeReader.OSHandleCore(Detach: Boolean): TOSHandle;
begin
  if Detach then
    Result := FHandle.DetachOSHandle
  else
    Result := FHandle.OSHandle;
end;

constructor TPipeWriter.Create(const Handle: TPipeHandle);
begin
  inherited Create;
  FHandle := Handle;
end;

function TPipeWriter.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the write end of a pipe cannot be read');
end;

function TPipeWriter.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := WriteHandle(FHandle, Buffer, Offset, Count);
end;

procedure TPipeWriter.CloseCore;
begin
  CloseHandle(FHandle);
end;

function TPipeWriter.PollSourceCore: TPollSource;
begin
  Result := FHandle.PollSource;
end;

function TPipeWriter.OSHandleCore(Detach: Boolean): TOSHandle;
begin
  if Detach then
    Result := FHandle.DetachOSHandle
  else
    Result := FHandle.OSHandle;
end;

{$I Puy.IO.Pipes/TNamedPipe.Implementation.inc}
{$I Puy.IO.Pipes/TFifo.Implementation.inc}

end.
