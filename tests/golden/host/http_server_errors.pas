// puy-test: clock=1795178096000000000, random=12345
program HttpServerErrors;

// Exceptions of the handler: OnError gets the request and the exception, the client gets 500
// before the answer starts and a cut connection after. With no OnError (or when OnError
// fails), the server writes a structured error log. Also checks the arguments.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer;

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

// Serves Input on a connection in memory and prints what the server wrote, a line per line
// of the answer.
procedure Serve(const Server: THttpServer; const Input: string);
begin
  var Connection := TDuplex.Create(Input);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  var Text := Connection.Output;
  if Text = '' then
    WriteLn('(no answer)')
  else
    WriteLn(StringReplace(Text, #13#10, '|'#10, [TReplaceFlag.rfReplaceAll]));
  WriteLn('--');
end;

function Fail(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/nil' then
    Exit(nil);
  if Request.Path = '/writer' then
    Exit(THttpServerResponse.Writer(
      procedure(Body: TStream)
      begin
        Body.WriteText('partial');
        raise EInvalidOperation.Create('the writer failed');
      end, 'text/plain'));
  if Request.Path = '/canceled' then
    raise ECanceledError.Create('the handler gave up');
  raise EConvertError.Create('the handler failed');
end;

procedure Check(const What: string; const Action: TProc);
begin
  try
    Action();
    WriteLn(What, ': no exception');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var ServerOptions := THttpServerOptions.Default;
  ServerOptions.TrustRequestIdHeader := True;
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := Fail(Request);
    end, ServerOptions);
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      WriteLn('OnError: ', Request.Method, ' ', Request.Path, ': ', E.ClassName, ': ', E.Message);
    end;

  // An exception of the handler: OnError, then 500 before the answer starts and the close.
  Serve(Server, 'GET /fail HTTP/1.1'#13#10'Host: h'#13#10#13#10'GET /never HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  Serve(Server, 'GET /nil HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  // After the answer started, the connection closes with the body cut short.
  Serve(Server, 'GET /writer HTTP/1.1'#13#10'Host: h'#13#10#13#10);
  // ECanceledError closes the connection with no answer and no report.
  Serve(Server, 'GET /canceled HTTP/1.1'#13#10'Host: h'#13#10#13#10);

  // An exception of OnError, and no OnError: a structured error log.
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      raise EInvalidOperation.Create('OnError failed too');
    end;
  Serve(Server, 'GET /fail?x HTTP/1.1'#13#10'Host: h'#13#10'X-Request-Id: on-error'#13#10#13#10);
  Server.OnError := nil;
  Serve(Server, 'POST /fail HTTP/1.0'#13#10'X-Request-Id: handler-error'#13#10#13#10);

  // The arguments.
  Check('Create nil', procedure begin THttpServer.Create(nil); end);
  var Options := THttpServerOptions.Default;
  WriteLn('defaults: ', Options.ReadHeaderTimeout, ' ', Options.ReadTimeout, ' ', Options.WriteTimeout,
    ' ', Options.IdleTimeout, ' ', Options.MaxConnections, ' ', Options.Limits.MaxBodySize);
  Options.IdleTimeout := -2;
  Check('IdleTimeout', procedure begin THttpServer.Create(Fail, Options); end);
  Options := THttpServerOptions.Default;
  Options.MaxConnections := 0;
  Check('MaxConnections', procedure begin THttpServer.Create(Fail, Options); end);
  Options := THttpServerOptions.Default;
  Options.Limits.MaxHeaderCount := 0;
  Check('Limits', procedure begin THttpServer.Create(Fail, Options); end);
  Check('Zero options', procedure begin THttpServer.Create(Fail, Default(THttpServerOptions)); end);
  Check('Run', procedure begin Server.Run; end);
  Check('ServeConnection nil', procedure begin Server.ServeConnection(nil, TIPEndPoint.Parse('127.0.0.1:1')); end);
end.
