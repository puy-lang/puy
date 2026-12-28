// puy-test: test-fs=slow, clock=0
program FileWriteShared;

// While a write to a file waits, another task changes the array being written in each of the ways
// a program has. The file gets what the array held when the write began, and the change does what
// it does to any array (spec/stdlib/System.Classes/TStream.md 3; design/host-interface.md 3.9).
// A write left behind by its task (AbandonBlocking) goes on with what the array held as well.
// The array is written whole, so the write reads it where it is; of a part, a copy is made when
// the write begins.

uses
  System.SysUtils, System.Classes, System.IOUtils, System.Generics.Collections, System.Rtti,
  Puy.Console, Puy.Tasks, Puy.Isolates;

const
  Size = 8192;

type
  TChange = reference to procedure(var Data: TBytes);

var
  Gates: Integer = 0;

function Pattern: TBytes;
begin
  SetLength(Result, Size);
  for var I := 0 to Size - 1 do
    Result[I] := Byte(I * 7 mod 256);
end;

function Describe(const Data: TBytes): string;
begin
  var Sum := 0;
  for var B in Data do
    Inc(Sum, B);
  Result := Format('%d bytes, sum %d', [Length(Data), Sum]);
  if Length(Data) > 1 then
    Result := Result + Format(', first %d %d', [Data[0], Data[1]]);
end;

// Ends the writes waiting
procedure OpenGate;
begin
  Inc(Gates);
  TDirectory.CreateDirectory('/gate' + IntToStr(Gates));
end;

// Changes an array while it is written: by a task that waits for the write, or, with Abandon,
// by a write its task has left behind (then nothing else refers to the array).
function Changed(const Change: TChange; Abandon: Boolean): string;
begin
  var Data := Pattern;
  var Written := Data;
  var T: ITask := nil;
  if Abandon then
    try
      TTask.WithTimeout(10, procedure begin TFile.WriteAllBytes('a.bin', Written); end,
        [TTimeoutOption.AbandonBlocking]);
    except
      on ETimeoutError do begin end;
    end
  else
    T := TTask.Future(procedure begin TFile.WriteAllBytes('a.bin', Written); end);
  Sleep(1);
  Written := nil;
  Change(Data);
  Result := Describe(Data);
  OpenGate;
  if T <> nil then
    T.Wait;
  Sleep(1);
  // Once more when the write has ended: the array is an ordinary one
  if Data <> nil then
  begin
    Data[0] := 99;
    if Data[0] <> 99 then
      WriteLn('  not written');
  end;
  var InFile := Describe(TFile.ReadAllBytes('a.bin'));
  if InFile <> Describe(Pattern) then
    WriteLn('  the file: ', InFile);
end;

procedure Check(const Name: string; const Change: TChange);
begin
  var Waiting := Changed(Change, False);
  WriteLn(Name, ': ', Waiting);
  var Left := Changed(Change, True);
  if Left <> Waiting then
    WriteLn('  abandoned: ', Left);
end;

procedure SetTo(var B: Byte; Value: Byte);
begin
  B := Value;
end;

procedure SetFirst(var A: array of Byte);
begin
  A[0] := 200;
end;

// Puts the array Next, which is being written, in the place of the one that lent B
procedure Replace(var B: Byte; var Data: TBytes; const Next: TBytes);
begin
  Data := Next;
  B := 200;
end;

function CopyChanged(A: array of Byte): Integer;
begin
  A[0] := 201;
  Result := A[0];
end;

begin
  Check('nothing', procedure(var Data: TBytes) begin end);
  Check('an element', procedure(var Data: TBytes) begin Data[1] := 200; end);
  Check('through another variable', procedure(var Data: TBytes)
    begin
      var Other := Data;
      Other[0] := 200;
    end);
  Check('cut', procedure(var Data: TBytes) begin SetLength(Data, 10); end);
  Check('cut, shared', procedure(var Data: TBytes)
    begin
      var Other := Data;
      SetLength(Data, 10);
      Data[0] := 1;
      WriteLn('  the other: ', Describe(Other));
    end);
  Check('grown', procedure(var Data: TBytes)
    begin
      SetLength(Data, Size + 2);
      Data[Size + 1] := 3;
    end);
  Check('emptied', procedure(var Data: TBytes) begin SetLength(Data, 0); end);
  Check('let go of', procedure(var Data: TBytes) begin Data := nil; end);
  Check('appended to', procedure(var Data: TBytes)
    begin
      Insert(5, Data, Length(Data));
      Data := Data + [6];
    end);
  Check('inserted into', procedure(var Data: TBytes) begin Insert(5, Data, 0); end);
  Check('deleted from', procedure(var Data: TBytes) begin Delete(Data, 0, 2); end);
  Check('an element lent', procedure(var Data: TBytes) begin SetTo(Data[1], 200); end);
  Check('lent as an open array', procedure(var Data: TBytes) begin SetFirst(Data); end);
  Check('passed by value', procedure(var Data: TBytes) begin WriteLn('  ', CopyChanged(Data)); end);
  Check('sorted', procedure(var Data: TBytes) begin TArray.Sort<Byte>(Data); end);
  Check('copied into', procedure(var Data: TBytes) begin TArray.Copy<Byte>(Data, Data, 0, 1, 9); end);
  Check('filled', procedure(var Data: TBytes) begin TArray.Fill<Byte>(Data, 200, 1, 2); end);
  Check('a stream on it', procedure(var Data: TBytes)
    begin
      var S := TBytesStream.Create(Data);
      S.Position := 1;
      S.WriteData(Byte(200));
    end);
  Check('read into', procedure(var Data: TBytes)
    begin
      var S := TBytesStream.Create([11, 12]);
      S.Read(Data, 0, 2);
    end);
  Check('read into from the console', procedure(var Data: TBytes)
    begin
      TConsole.Input.Read(Data, 0, 2);
    end);
  Check('given back to', procedure(var Data: TBytes)
    begin
      var Other: TBytes := [1, 2];
      Replace(Other[1], Other, Data);
      WriteLn('  the other: ', Describe(Other));
    end);
  Check('through a TValue', procedure(var Data: TBytes)
    begin
      var V := TValue.From<TBytes>(Data);
      V.SetArrayElement(0, TValue.From<Byte>(200));
    end);
  Check('copied', procedure(var Data: TBytes)
    begin
      var Part := Copy(Data, 1, 3);
      Part[0] := 0;
      WriteLn('  the copy: ', Describe(Part));
    end);
  Check('copied to an isolate', procedure(var Data: TBytes)
    begin
      var Given := Data;
      var F := TIsolate.Run<Integer>(function: Integer
        begin
          var Own := Given;
          Own[0] := 200;
          Result := Length(Own) + Own[0];
        end);
      WriteLn('  ', F.Value);
    end);
  Check('moved to a channel', procedure(var Data: TBytes)
    begin
      var C := TChannel<TBytes>.Create(1);
      C.Send(Data);
      Data := C.Receive;
      Data[0] := 200;
    end);
  Check('written again', procedure(var Data: TBytes)
    begin
      var Again := Data;
      var T := TTask.Future(procedure begin TFile.WriteAllBytes('b.bin', Again); end);
      Sleep(1);
      Data[0] := 200;
      OpenGate;
      T.Wait;
      WriteLn('  ', Describe(TFile.ReadAllBytes('b.bin')));
    end);

  // The memory of a stream, cleared where the stream is cut
  var M := TMemoryStream.Create;
  M.WriteBuffer(Pattern, Size);
  var Saving := TTask.Future(procedure begin M.SaveToFile('stream.bin'); end);
  Sleep(1);
  M.Size := Size - 10;
  M.Size := Size;
  OpenGate;
  Saving.Wait;
  WriteLn('a stream: ', Describe(M.ToBytes), '; ', Describe(TFile.ReadAllBytes('stream.bin')));

  // A part of an array
  var Data := Pattern;
  var T := TTask.Future(procedure
    begin
      var S := TFileStream.Create('part.bin', fmCreate);
      S.WriteBuffer(Data, 1, 3);
      S.Close;
    end);
  Sleep(1);
  Data[1] := 200;
  OpenGate;
  T.Wait;
  WriteLn('a part: ', Describe(TFile.ReadAllBytes('part.bin')));
end.
