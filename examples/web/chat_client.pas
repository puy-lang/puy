program ChatClient;

// A chat client in the browser (docs/guide/web.md): it joins the room of chat_server.pas over the
// browser's WebSocket, says a few lines, hears them back from the server, and leaves. Build it
// with `puy build --target web chat_client.pas` and open the page from the chat server
// (`--root`), or pass the room's URL as the first argument (the "args" of the page's options).
//
// A TRemoteChannel<TChatLine> on the WebSocket carries each line as one binary message (CBOR),
// as in ../chat_room.pas: the same code runs natively too, where TWebSocket speaks the protocol
// over a socket instead of the browser's WebSocket.

uses
  Puy.IO.Channels,
  Puy.Net.WebSocket,
  System.SysUtils;

type
  // The record chat_server.pas sends and receives
  TChatLine = record
    From: string;
    Text: string;
  end;

function Line(const Text: string): TChatLine;
begin
  Result := Default(TChatLine);
  Result.Text := Text;
end;

procedure Hear(const Channel: TRemoteChannel<TChatLine>);
begin
  var Heard := Channel.Receive;
  WriteLn(Heard.From, ': ', Heard.Text);
end;

begin
  var Url := 'ws://127.0.0.1:8080/chat';
  if ParamCount >= 1 then
    Url := ParamStr(1);
  WriteLn('joining ', Url);
  // In the browser, the WebSocket of the page: the browser sends the page's Origin, which the
  // server checks (chat_server.pas --allow-origin)
  var Channel := TRemoteChannel<TChatLine>.Create(TWebSocket.Connect(Url));
  Channel.Send(Line('browser'));
  Hear(Channel);
  var Lines: TArray<string> := ['hello from the browser', 'Pascal on WebAssembly'];
  for var Text in Lines do
  begin
    Channel.Send(Line(Text));
    // The server sends every line to everyone in the room, this client too
    Hear(Channel);
  end;
  // Says that this side sends no more, which ends the server's loop over the channel, then
  // runs the closing handshake of the WebSocket
  Channel.Connection.Close;
  WriteLn('left the room');
end.
