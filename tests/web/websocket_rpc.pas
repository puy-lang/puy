program WebSocketRpc;

// A TRpcEndpoint over the browser's WebSocket (docs/design/websocket.md 6.10): the browser calls
// the server, and serves the calls and the notifications of the server, which the server makes
// while it answers the browser's call.

uses
  Puy.IO.Rpc,
  Puy.Net.WebSocket,
  Puy.Tasks,
  System.SysUtils;

begin
  var Ws := TWebSocket.Connect(GetEnvironmentVariable('PUY_TEST_WEBSOCKET_URL') + '/rpc');
  var Rpc := TRpcEndpoint.Create(Ws);
  Rpc.Register<string, Integer>(
    'client.progress',
    function(Text: string): Integer
    begin
      WriteLn('progress: ', Text);
      Result := 0;
    end
  );
  Rpc.Register<string, string>(
    'client.ask',
    function(Question: string): string
    begin
      WriteLn('asked: ', Question);
      Result := 'yes';
    end
  );
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(
        procedure
        begin
          Rpc.Serve;
        end
      );
      WriteLn('square: ', Rpc.Call<Integer, Integer>('server.square', 12));
      WriteLn(Rpc.Call<string, string>('job.start', 'resize'));
      try
        Rpc.Call<Integer, Integer>('no.such', 1);
      except
        on E: ERemoteError do
          WriteLn('unknown: ', Ord(E.Kind));
      end;
      Rpc.Close;
    end
  );
  WriteLn('served');
end.
