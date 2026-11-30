program SharedFrozenValues;

// The blocks of `TShared<T>` and of the strings borrowed from its frozen value are let go of
// like any other (docs/spec/isolates.md 5.5, 7.3): a borrowed string outlives the `TShared<T>`
// it came from, copies read out are freed with their variables, and nothing is left at the end.
// The frozen value counts toward the usage of the process, not of the isolate: a temporary
// string given to `Create` moves out of the isolate's heap, and a variable's is copied out of it.

uses
  System.SysUtils, Puy.Isolates, Puy.Runtime;

type
  TItem = record
    Name: string;
    Values: TArray<Integer>;
  end;
  TBag = record
    Items: TArray<TItem>;
    Note: TShared<string>;
  end;
  THolder = class
    Bag: TShared<TBag>;
  end;

function MakeBag: TBag;
begin
  Result := Default(TBag);
  SetLength(Result.Items, 3);
  Result.Items[1].Name := 'item ' + IntToStr(1);
  Result.Items[1].Values := [4, 5, 6];
  Result.Note := TShared<string>.Create('note ' + IntToStr(2));
end;

var
  S: TShared<TBag>;
  Kept, Big: string;
  Item: TItem;
  H: THolder;
  Before: Int64;

begin
  S := TShared<TBag>.Create(MakeBag);
  Kept := S.Value.Items[1].Name;
  Item := S.Value.Items[1];
  S := Default(TShared<TBag>);
  WriteLn(Kept, ' ', Item.Values[2], ' ', S.IsEmpty);
  H := THolder.Create;
  H.Bag := TShared<TBag>.Create(MakeBag);
  WriteLn(H.Bag.Value.Note.Value);
  H.Free;
  S := TShared<TBag>.Create(MakeBag);
  Kept := StringOfChar('x', 100000);
  Before := TMemory.IsolateUsed;
  // The text of the temporary moves to the frozen value, and the string read out borrows it
  Big := TShared<string>.Create(Kept + 'y').Value;
  WriteLn(TMemory.IsolateUsed - Before < 1000, ' ', Length(Big));
  // The variable's text is copied to the frozen value, out of the isolate's heap
  Big := TShared<string>.Create(Kept).Value;
  WriteLn(TMemory.IsolateUsed - Before < 1000, ' ', Big = Kept);
  Big := Big + 'z';
  WriteLn(TMemory.IsolateUsed - Before > 100000, ' ', Length(Big));
end.
