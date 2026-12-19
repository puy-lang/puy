program MessageStreamTasks;

// Sends from several tasks on one TMessageStream are written one message at a time, and
// receives from several tasks each get whole messages, even when the stream lets other tasks
// run in the middle of a write or a read.
uses
  System.SysUtils, System.Classes, Puy.IO.Messages, Puy.Tasks;

type
  // Reads and writes one byte at a time and lets other tasks run between the bytes.
  TSlowStream = class(TMemoryStream)
  public
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
  end;

function TSlowStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  TTask.Yield;
  if Count > 1 then
    Count := 1;
  Result := inherited Read(Buffer, Offset, Count);
end;

function TSlowStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  for var I := 0 to Count - 1 do
  begin
    inherited Write(Buffer, Offset + I, 1);
    TTask.Yield;
  end;
  Result := Count;
end;

function Filled(Value: Byte; Count: Integer): TBytes;
begin
  SetLength(Result, Count);
  for var I := 0 to Count - 1 do
    Result[I] := Value;
end;

begin
  var Data := TSlowStream.Create;
  var Conn: IMessageConnection := TMessageStream.Create(TMemoryStream.Create, Data);
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      for var I := 1 to 3 do
      begin
        var Value := Byte(I);
        G.Future(
          procedure
          begin
            Conn.SendMessage(Filled(Value, 4));
          end);
      end;
    end);
  Conn.CloseSend;

  Data.Position := 0;
  var Reader: IMessageConnection := TMessageStream.Create(Data, TMemoryStream.Create);
  var Results: TArray<string> := nil;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      for var I := 1 to 3 do
        G.Future(
          procedure
          begin
            var Message: TBytes := nil;
            Reader.ReceiveMessage(Message);
            var Text := '';
            for var B in Message do
              Text := Text + IntToStr(B);
            Results := Results + [Text];
          end);
    end);
  for var Text in Results do
    WriteLn(Text);
  var Message: TBytes;
  WriteLn('end: ', Reader.ReceiveMessage(Message), ' ', Length(Message));
end.
