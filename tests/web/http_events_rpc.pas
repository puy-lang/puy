program HttpEventsRpc;

// What runs over THTTPClient runs in the browser too: server-sent events read from the body of
// OpenStream (not EventSource), and TRpcHttpClient's calls, errors and notifications.

uses
  System.SysUtils,
  Puy.IO.Rpc,
  Puy.Net.EventStream,
  Puy.Net.HttpClient,
  Puy.Net.HttpRpc;

begin
  var Base := GetEnvironmentVariable('PUY_TEST_HTTP');
  var Client := THTTPClient.Create;
  var R := Client.OpenStream('GET', Base + '/events');
  WriteLn(R.MimeType);
  for var E in TEventStreamReader.Create(R.ContentStream) do
    WriteLn(E.Event, ': ', E.Data);
  var Rpc := TRpcHttpClient.Create(Base + '/rpc');
  WriteLn(Rpc.Call<string, string>('echo', 'héllo'));
  try
    Rpc.Call<string, string>('nope', 'x');
  except
    on E: ERemoteError do
      WriteLn(E.ClassName, ' ', E.RemoteClassName, ': ', E.Message);
  end;
  Rpc.Notify<Integer>('tick', 1);
  Rpc.Close;
  WriteLn('done');
end.
