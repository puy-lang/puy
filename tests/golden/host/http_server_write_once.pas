// puy-test: clock=1795178096000000000, random=12345
program HttpServerWriteOnce;

// The head of a response and a body in memory of up to 16 KiB go out in one write; a larger
// body, a stream and a writer follow the head in writes of their own. A failed write of the
// head with its body is a failed write of the head: OnResponse is not called. A failed write
// of a body after the head was written is reported to OnResponse, as before.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer;

type
  // A connection in memory: reads the bytes given to Create, counts the writes, and fails the
  // write numbered FailAt (counted from 1; 0 for none).
  TCounting = class(TStream)
  private
    FInput: TBytesStream;
    FWrites: Integer;
    FBytes: Int64;
    FFailAt: Integer;
  public
    constructor Create(const Input: string; FailAt: Integer);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

constructor TCounting.Create(const Input: string; FailAt: Integer);
begin
  inherited Create;
  FInput := TBytesStream.Create(TEncoding.UTF8.GetBytes(Input));
  FFailAt := FailAt;
end;

function TCounting.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInput.Read(Buffer, Offset, Count);
end;

function TCounting.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Inc(FWrites);
  if FWrites = FFailAt then
    raise EInOutError.Create('the peer went away');
  FBytes := FBytes + Count;
  Result := Count;
end;

function TCounting.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/small' then
    Exit(THttpServerResponse.Text('hello'));
  if Request.Path = '/limit' then
    Exit(THttpServerResponse.Bytes(TEncoding.UTF8.GetBytes(StringOfChar('a', 16384)),
      'application/octet-stream'));
  if Request.Path = '/large' then
    Exit(THttpServerResponse.Bytes(TEncoding.UTF8.GetBytes(StringOfChar('b', 16385)),
      'application/octet-stream'));
  if Request.Path = '/stream' then
    Exit(THttpServerResponse.Stream(TBytesStream.Create(TEncoding.UTF8.GetBytes('0123456789')),
      'text/plain'));
  if Request.Path = '/empty' then
    Exit(THttpServerResponse.Empty);
  Result := THttpServerResponse.Writer(
    procedure(Body: TStream)
    begin
      Body.WriteText('abc');
    end, 'text/plain');
end;

// Serves one GET of Path and prints the writes the server made.
procedure Serve(const Server: THttpServer; const Path: string; FailAt: Integer = 0);
begin
  var Connection := TCounting.Create('GET ' + Path + ' HTTP/1.1'#13#10'Host: h'#13#10#13#10, FailAt);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  WriteLn(Path, ': ', Connection.FWrites, ' writes, ', Connection.FBytes, ' bytes written');
end;

begin
  var Server := THttpServer.Create(Handle);
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      WriteLn('OnError: ', Request.Target, ': ', E.ClassName, ': ', E.Message);
    end;
  Server.OnResponse :=
    procedure(Request: THttpServerRequest; Info: THttpServerResponseInfo)
    begin
      WriteLn('OnResponse: ', Request.Target, ' ', Info.Status, ' ', Info.BodyBytes);
    end;

  // One write for the head and a body of up to 16 KiB (and for a head alone).
  Serve(Server, '/small');
  Serve(Server, '/limit');
  Serve(Server, '/empty');
  // The head, then the body.
  Serve(Server, '/large');
  Serve(Server, '/stream');
  // The head, the chunk and the last chunk.
  Serve(Server, '/writer');

  // The write of the head with its body fails: no OnResponse.
  Serve(Server, '/small', 1);
  // The write of a body after its head fails: OnResponse with the bytes given to the body.
  Serve(Server, '/stream', 2);
end.
