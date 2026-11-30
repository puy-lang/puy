program HttpClientUnavailable;

// The asynchronous methods and the events of Delphi's THTTPClient are E3022 with what to use
// instead (Puy.Net.HttpClient's list; requirements §8.6, docs/design/http.md 4.1).

uses
  Puy.Net.HttpClient;

begin
  var Client := THTTPClient.Create;
  Client.BeginGet('http://example.com/');
  Client.BeginDelete('http://example.com/');
  Client.BeginExecute('GET', 'http://example.com/');
  Client.BeginHead('http://example.com/');
  Client.BeginOptions('http://example.com/');
  Client.BeginPatch('http://example.com/', '');
  Client.BeginPost('http://example.com/', '');
  Client.BeginPut('http://example.com/', '');
  Client.EndAsyncHTTP(nil);
  Client.OnAuthEvent := nil;
  Client.OnNeedClientCertificate := nil;
  Client.OnReceiveData := nil;
  Client.OnRequestCompleted := nil;
  Client.OnRequestError := nil;
  Client.OnSendData := nil;
  Client.OnValidateServerCertificate := nil;
end.
