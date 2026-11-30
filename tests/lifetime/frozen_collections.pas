program FrozenCollections;

// The frozen dictionaries and sets let go of what they read out like any other value
// (docs/spec/isolates.md 5.5, chapter 6): a key or value read out outlives the dictionary, the
// arrays of `Keys`, `Values` and `ToArray` and the pairs of `for..in` are freed with their
// variables, a dictionary held in a class or a `TShared<T>` goes with it, and nothing is left at
// the end. The table is out of the isolate's heap once made.

uses
  System.SysUtils, System.Generics.Collections, Puy.Collections, Puy.Isolates, Puy.Runtime;

type
  TEntry = record
    Name: string;
    Lines: TArray<string>;
  end;
  THolder = class
    Table: TFrozenDictionary<string, TEntry>;
  end;

function Entry(const Name: string): TEntry;
begin
  Result := Default(TEntry);
  Result.Name := Name;
  Result.Lines := [Name + ' 1', Name + ' 2'];
end;

function MakeTable(N: Integer): TFrozenDictionary<string, TEntry>;
var
  Source: TDictionary<string, TEntry>;
  I: Integer;
begin
  Source := TDictionary<string, TEntry>.Create;
  try
    for I := 1 to N do
      Source.Add('key ' + IntToStr(I), Entry('entry ' + IntToStr(I)));
    Result := TFrozenDictionary<string, TEntry>.Create(Source);
  finally
    Source.Free;
  end;
end;

var
  D: TFrozenDictionary<string, TEntry>;
  E: TEntry;
  P: TPair<string, TEntry>;
  Kept: string;
  Keys: TArray<string>;
  H: THolder;
  S: TShared<TFrozenDictionary<string, TEntry>>;
  Names: TFrozenSet<string>;
  Before: Int64;

begin
  D := MakeTable(3);
  E := D['key 2'];
  Kept := D.Keys[0];
  for P in D do
    Write(P.Value.Lines[1], '; ');
  WriteLn;
  Keys := D.Keys;
  D := Default(TFrozenDictionary<string, TEntry>);
  WriteLn(E.Name, ' ', E.Lines[0], ' ', Kept, ' ', Length(Keys));

  H := THolder.Create;
  H.Table := MakeTable(2);
  WriteLn(H.Table['key 1'].Name);
  H.Free;

  S := TShared<TFrozenDictionary<string, TEntry>>.Create(MakeTable(2));
  WriteLn(S.Value.Count, ' ', Length(S.Value.ToArray));
  Names := TFrozenSet<string>.Create(['a', 'b' + IntToStr(1)]);
  WriteLn(Names.ToArray[1]);

  // A big table: once frozen, nothing of it is left in the isolate's heap (made once before, so
  // that the heap's own tables have grown)
  D := MakeTable(10000);
  D := Default(TFrozenDictionary<string, TEntry>);
  Before := TMemory.IsolateUsed;
  D := MakeTable(10000);
  WriteLn(TMemory.IsolateUsed - Before < 1000, ' ', D.Count);
end.
