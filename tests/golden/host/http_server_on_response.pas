// puy-test: clock=1795178096000000000, random=12345
program HttpServerOnResponse;

// OnResponse: called once per request given to the handler, after the answer, with the status
// sent and the bytes of the body (not the head or the chunk framing); not called for the
// requests refused before the handler, nor when no answer was sent. Its exceptions go to
// OnError and the connection carries on.

uses
  System.SysUtils, System.Classes, System.StrUtils, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer;

type
  // A connection in memory: reads the bytes given to Create, keeps the bytes written.
  TDuplex = class(TStream)
  private
    FInput: TBytesStream;
    FOutput: TBytesStream;
  public
    constructor Create(const Input: string);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    function Output: string;
  end;

constructor TDuplex.Create(const Input: string);
begin
  inherited Create;
  FInput := TBytesStream.Create(TEncoding.UTF8.GetBytes(Input));
  FOutput := TBytesStream.Create;
end;

function TDuplex.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInput.Read(Buffer, Offset, Count);
end;

function TDuplex.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FOutput.Write(Buffer, Offset, Count);
end;

function TDuplex.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TDuplex.Output: string;
begin
  Result := TEncoding.UTF8.GetString(FOutput.Bytes, 0, FOutput.Size);
end;

// Serves Input on a connection in memory and prints the status lines the server wrote.
procedure Serve(const Server: THttpServer; const Input: string);
begin
  var Connection := TDuplex.Create(Input);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  // A status line may follow the body of the previous answer on the same line.
  for var Line in SplitString(Connection.Output, #10) do
    if Pos('HTTP/1.1 ', Line) > 0 then
      WriteLn('answer: ', Trim(Copy(Line, Pos('HTTP/1.1 ', Line), Length(Line))));
  WriteLn('--');
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/text' then
    Exit(THttpServerResponse.Text('hello'));
  if Request.Path = '/chunked' then
    Exit(THttpServerResponse.Writer(
      procedure(Body: TStream)
      begin
        Body.WriteText('abc');
        Body.WriteText('defg');
      end, 'text/plain'));
  if Request.Path = '/stream' then
    Exit(THttpServerResponse.Stream(TBytesStream.Create(TEncoding.UTF8.GetBytes('0123456789')),
      'text/plain', 404));
  if Request.Path = '/partial' then
    Exit(THttpServerResponse.Writer(
      procedure(Body: TStream)
      begin
        Body.WriteText('partial');
        raise EInvalidOperation.Create('the writer failed');
      end, 'text/plain'));
  if Request.Path = '/body' then
    Exit(THttpServerResponse.Text(Request.ContentAsString));
  if Request.Path = '/canceled' then
    raise ECanceledError.Create('the handler gave up');
  if Request.Path = '/empty' then
    Exit(THttpServerResponse.Empty);
  raise EConvertError.Create('the handler failed');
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
      WriteLn('OnResponse: ', Request.Method, ' ', Request.Target, ' ', Info.Status, ' ',
        Info.BodyBytes, ' ', Info.Elapsed.Ticks >= 0);
    end;

  // Bodies of known length, HEAD (no body), chunked (the payload only), a stream, 204.
  Serve(Server, 'GET /text HTTP/1.1'#13#10'Host: h'#13#10#13#10 +
    'HEAD /text HTTP/1.1'#13#10'Host: h'#13#10#13#10 +
    'GET /chunked HTTP/1.1'#13#10'Host: h'#13#10#13#10 +
    'GET /stream HTTP/1.1'#13#10'Host: h'#13#10#13#10 +
    'GET /empty HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  // The 500 after an exception of the handler.
  Serve(Server, 'GET /fail HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  // A body cut short after the answer started: the bytes sent.
  Serve(Server, 'GET /partial HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  // A request body the server refuses while the handler reads it.
  Serve(Server, 'POST /body HTTP/1.1'#13#10'Host: h'#13#10'Transfer-Encoding: chunked'#13#10#13#10 +
    'zz'#13#10);
  // No answer: no call.
  Serve(Server, 'GET /canceled HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  // Refused before the handler: no call.
  Serve(Server, 'CONNECT h:443 HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  Serve(Server, 'GET relative HTTP/1.1'#13#10'Host: h'#13#10#13#10);

  // An exception of OnResponse goes to OnError; the next request is served.
  Server.OnResponse :=
    procedure(Request: THttpServerRequest; Info: THttpServerResponseInfo)
    begin
      raise EInvalidOperation.Create('OnResponse failed');
    end;
  Serve(Server, 'GET /text HTTP/1.1'#13#10'Host: h'#13#10#13#10 +
    'GET /empty HTTP/1.1'#13#10'Host: h'#13#10#13#10);

  // An ECanceledError of OnResponse is not reported, like the handler's; the next request is served.
  Server.OnResponse :=
    procedure(Request: THttpServerRequest; Info: THttpServerResponseInfo)
    begin
      raise ECanceledError.Create('OnResponse gave up');
    end;
  Serve(Server, 'GET /text HTTP/1.1'#13#10'Host: h'#13#10#13#10 +
    'GET /empty HTTP/1.1'#13#10'Host: h'#13#10#13#10);
end.
