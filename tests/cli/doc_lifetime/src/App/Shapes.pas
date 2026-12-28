unit App.Shapes;

interface

uses
  System.Classes, System.Generics.Collections, App.Base, App.Hidden as H;

type
  // Only the declaration in full shows it
  TNode = class;

  TPlain = class
  end;

  TNode = class(TRefObject)
  end;

  TShort = class(TPlain);

  // Another name for `TRefObject`
  TShared = class(TInterfacedObject)
  end;

  EShape = class(Exception);

  IShape = interface
  end;

  // Without a parent, only an interface
  TShape = class(IShape)
  end;

  TLog = class(TFileStream)
  end;

  TShapes = class(TObjectList<TPlain>)
  end;

  // Through an alias of another unit
  TFromAlias = class(TBaseAlias)
  end;

  // The number of type arguments tells `TBox` and `TBox<T>` apart
  TFromBox = class(TBox)
  end;

  TFromGenericBox = class(TBox<TPair<Integer, string>>)
  end;

  // `App.Hidden` is only seen as `H`: this is the `TItem` of `App.Base`
  TFromItem = class(TItem)
  end;

  TFromHidden = class(H.TItem)
  end;

  TFromQualified = class(App.Base.TOuter.TInner)
  end;

  /// A documented class.
  TOuter = class(App.Base.TOuter)
  public type
    /// A nested class whose parent is nested in the parent of `TOuter`.
    TChild = class(TInner)
    end;
  end;

  TPoint = record
  type
    TCorner = class(TNode)
    end;
  end;

  // Neither has a lifetime of its own
  TNodeClass = class of TNode;
  TNodeAlias = TNode;

  TNodeHelper = class helper for TNode
    procedure Draw;
  end;

implementation

procedure TNodeHelper.Draw;
begin
end;

end.
