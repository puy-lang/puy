// puy-test: native-only
program RpcEndpointPipes;

// TRpcEndpoint over two anonymous pipes (TMessageStream): calls in both directions, then B's pipe
// to A is closed without the end of messages: A cancels its handler running, its next call ends
// with ERemoteError (Disconnected), its Serve returns without an exception and sends its end, so
// B's call waiting for that handler ends with ERemoteError (Canceled), and B's Serve returns.
uses
  System.SysUtils, System.Classes, Puy.Isolates, Puy.IO.Pipes, Puy.IO.Rpc, Puy.Tasks;

begin
  var AReader: TPipeReader;
  var BReader: TPipeReader;
  var AWriter: TPipeWriter;
  var BWriter: TPipeWriter;
  TPipe.Create(AReader, BWriter);
  TPipe.Create(BReader, AWriter);
  var Started := TChannel<Integer>.Create(1);
  // Nothing is sent on it: the handler waits until it is canceled
  var Never := TChannel<Integer>.Create;
  var A := TRpcEndpoint.Create(AReader, AWriter);
  var B := TRpcEndpoint.Create(BReader, BWriter);
  A.Register<string, Integer>('length',
    function(S: string): Integer
    begin
      Result := Length(S);
    end);
  B.Register<Integer, string>('repeat',
    function(N: Integer): string
    begin
      Result := StringOfChar('r', N);
    end);
  A.Register<Integer, Integer>('hang',
    function(N: Integer): Integer
    begin
      Started.Send(N);
      try
        Never.Receive;
      except
        on E: Exception do
        begin
          WriteLn('hang: stopped by ', E.ClassName);
          raise;
        end;
      end;
      Result := N;
    end);
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      var ServingA := G.Future(
        procedure
        begin
          A.Serve;
        end);
      var ServingB := G.Future(
        procedure
        begin
          B.Serve;
        end);
      WriteLn('length: ', B.Call<string, Integer>('length', StringOfChar('x', 100000)));
      WriteLn('repeat: ', Length(A.Call<Integer, string>('repeat', 70000)));

      var Waiting := G.Future(
        procedure
        begin
          try
            B.Call<Integer, Integer>('hang', 1);
          except
            on E: ERemoteError do
              WriteLn('waiting call: ', E.Kind, ': ', E.Message);
          end;
        end);
      Started.Receive;
      // B's side of the pipes goes away without the end of messages
      BWriter.Close;
      Waiting.Wait;
      ServingA.Wait;
      WriteLn('A: Serve returned');
      ServingB.Wait;
      WriteLn('B: Serve returned');
      try
        A.Call<Integer, string>('repeat', 1);
      except
        on E: ERemoteError do
          WriteLn('next call: ', E.Kind, ': ', E.Message);
      end;
    end);
  WriteLn('done');
end.
