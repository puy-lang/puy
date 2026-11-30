program IsolatesValues;

// The values passed to and from isolates are let go of in the isolate that started them
// (docs/spec/isolates.md 3, 14.2): the captured strings, arrays and records are copied and the
// originals stay with their variables; the futures, their bodies, the values made again and the
// exceptions made again go with the last reference, read or not. No block is left at the end.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

type
  TItem = record
    Name: string;
    Tags: TArray<string>;
  end;

function Count(const Item: TItem): Integer;
begin
  Result := Length(Item.Tags);
end;

begin
  var Item := Default(TItem);
  Item.Name := 'item';
  Item.Tags := ['a', 'b'];
  var Shared := Item.Tags;
  var F := TIsolate.Run<TItem>(
    function: TItem
    begin
      Result := Item;
      Result.Name := Result.Name + ' copied';
      Result.Tags[0] := 'changed';
    end);
  WriteLn(F.Value.Name, ' ', F.Value.Tags[0], ' ', Item.Tags[0], ' ', Shared[0]);

  var Unread := TIsolate.Run<TArray<string>>(
    function: TArray<string>
    begin
      Result := ['never', 'read', IntToStr(Count(Item))];
    end);
  var Failed := TIsolate.Run(procedure begin raise EConvertError.Create('not read') end);
  TTask.WaitForAll([Unread]);
  try
    TTask.WaitForAll([Failed]);
  except
    on E: EConvertError do
      WriteLn(E.Message);
  end;
  Unread := nil;
  Failed := nil;
  WriteLn('done');
end.
