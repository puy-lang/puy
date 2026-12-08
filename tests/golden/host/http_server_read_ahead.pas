// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpServerReadAhead;

// The server passes a request head and a chunked body to its reader in large reads, but never
// past the end of the request: a partial next head stays where Shutdown sees it, even after
// empty lines inside chunk data, trailers, and an empty line before the request line.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer, Puy.Tasks;

const
  PartialHead = 'GET /partial HTTP/1.1'#13#10'Host: a';

function ReadReply(const Reader: THttpReader): string;
begin
  var Head := Reader.ReadResponseHead;
  var Body := Reader.OpenResponseBody(Head, 'GET');
  var Bytes: TBytes;
  SetLength(Bytes, 100);
  var Text := '';
  var N := Body.Read(Bytes, 0, Length(Bytes));
  while N > 0 do
  begin
    Text := Text + TEncoding.UTF8.GetString(Bytes, 0, N);
    N := Body.Read(Bytes, 0, Length(Bytes));
  end;
  Result := IntToStr(Head.StatusCode) + ' [' + Head.Headers.Value('Connection') + '] ' + Text;
end;

function Escape(const S: string): string;
begin
  Result := S.Replace(#13, '\r').Replace(#10, '\n');
end;

// Completes the partial head after Shutdown: the server answers it and closes.
procedure FinishPartial(const Client: TTcpClient; const Reader: THttpReader);
begin
  Client.WriteText(#13#10#13#10);
  WriteLn(ReadReply(Reader));
  WriteLn('closed: ', Reader.ReadResponseHead = nil);
end;

begin
  var Options := THttpServerOptions.Default;
  Options.HandleSignals := False;
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text(Request.Path + ' ' + Escape(Request.ContentAsString));
    end, Options);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var EndPoint := Server.LocalEndPoints[0];
  // Chunk data with empty lines in it, a trailer, then a partial next head.
  var Chunked := TTcpClient.Connect(EndPoint);
  Chunked.WriteText('POST /chunked HTTP/1.1'#13#10'Host: a'#13#10'Transfer-Encoding: chunked'#13#10#13#10 +
    '6'#13#10'a'#10#13#10#13#10#13#10'4'#13#10#13#10#13#10#13#10 +
    '0'#13#10'X-Trailer: t'#13#10#13#10 + PartialHead);
  var ChunkedReader := THttpReader.Create(Chunked, THttpLimits.ClientDefault);
  WriteLn(ReadReply(ChunkedReader));
  // An empty line before the request line, two whole requests and a partial one in one write.
  var Pipelined := TTcpClient.Connect(EndPoint);
  Pipelined.WriteText(#13#10'GET /first HTTP/1.1'#13#10'Host: a'#13#10#13#10 +
    'POST /second HTTP/1.1'#13#10'Host: a'#13#10'Content-Length: 4'#13#10#13#10#13#10#13#10 + PartialHead);
  var PipelinedReader := THttpReader.Create(Pipelined, THttpLimits.ClientDefault);
  WriteLn(ReadReply(PipelinedReader));
  WriteLn(ReadReply(PipelinedReader));
  Server.Shutdown;
  FinishPartial(Chunked, ChunkedReader);
  FinishPartial(Pipelined, PipelinedReader);
  Running.Wait;
  WriteLn('Run returned');
end.
