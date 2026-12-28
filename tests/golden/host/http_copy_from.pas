// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpCopyFrom;

// A body read from the connection is copied to its end with CopyFrom, on the server and on the
// client; a decompression stream, whose length is not known, is sent as a body in chunks.

uses
  System.SysUtils, System.Classes, System.ZLib, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Net.HttpClient, Puy.Tasks;

function Unpacked(const S: string): TStream;
begin
  Result := TZDecompressionStream.Create(TBytesStream.Create(ZCompressStr(S)));
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/unpacked' then
    Exit(THttpServerResponse.Stream(Unpacked('from a decompression stream'), 'text/plain'));
  var M := TStringStream.Create;
  var N := M.CopyFrom(Request.Body);
  Result := THttpServerResponse.Text(
    Request.Headers.Value('Transfer-Encoding') + ' ' + IntToStr(N) + ' ' + M.DataString);
end;

begin
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Base := 'http://' + Server.LocalEndPoints[0].ToString;
  var Client := THTTPClient.Create;

  var Text := TStringStream.Create;
  var Streamed := Client.OpenStream('GET', Base + '/unpacked');
  WriteLn(Streamed.ContentLength, ' ', Text.CopyFrom(Streamed.ContentStream), ' ', Text.DataString);
  WriteLn(Client.Post(Base + '/', Unpacked('sent')).ContentAsString);

  Running.Cancel;
  try
    Running.Wait;
  except
    on ECanceledError do
      WriteLn('server stopped');
  end;
end.
