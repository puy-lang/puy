type
  TSerialErrorKind = (
    sekSyntax,
    sekTypeMismatch,
    sekOutOfRange,
    sekInvalidValue,
    sekMissingRequired,
    sekUnknownKey,
    sekUnknownSubtype,
    sekUnlistedSubtype,
    sekDepth,
    sekNotSerializable,
    sekNoConstructor,
    sekDuplicateName
  );

  // One error of a conversion: where (a JSON Pointer, '' for the top-level value), what kind,
  // and the text without the place.
  TSerialError = record
    Path: string;
    Kind: TSerialErrorKind;
    Message: string;
    constructor Create(const APath: string; AKind: TSerialErrorKind; const AMessage: string);
    // <Path>: <Message>, or (root): <Message> for the top-level value
    function ToString: string;
  end;

  // The errors of a conversion (never empty). The message is the first error, followed by the
  // number of the others, and by a note when the reader stopped at Options.MaxErrors.
  ESerializationError = class(Exception)
  private
    FErrors: TArray<TSerialError>;
  public
    constructor Create(const AErrors: TArray<TSerialError>; Stopped: Boolean = False); overload;
    property Errors: TArray<TSerialError> read FErrors;
  end;
