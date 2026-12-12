type
  // A translation that could not be read or parsed when its language was chosen (or by
  // LoadText). Line and Column start at 1; both are 0 when the file could not be read.
  ETranslationError = class(Exception)
  private
    FFileName: string;
    FLine: Integer;
    FColumn: Integer;
  public
    constructor Create(const Msg, FileName: string; Line, Column: Integer);
    property FileName: string read FFileName;
    property Line: Integer read FLine;
    property Column: Integer read FColumn;
  end;

  // The translations of the isolate and the language of the running task.
  TTranslations = class abstract
  private
    class procedure Activate(const Language: string); static;
    class function GetDefaultLanguage: string; static;
    class procedure SetDefaultLanguage(const Value: string); static;
  public
    // Registers <Path>/<tag>.po for each PO file of the directory (parsed when the language is
    // first chosen).
    class procedure LoadDirectory(const Path: string); static;
    // Registers a PO file as the translation of Language (the file name without its extension
    // when omitted), parsed when the language is first chosen.
    class procedure LoadFile(const Path: string; const Language: string = ''); static;
    // Parses Text as the PO translation of Language now.
    class procedure LoadText(const Language, Text: string); static;
    // The registered tags, in the order they were first registered.
    class function Languages: TArray<string>; static;
    // Whether Language, or a tag it falls back to, is registered.
    class function IsAvailable(const Language: string): Boolean; static;
    // The isolate's language ('' for the original texts). Assigning parses its translation.
    class property DefaultLanguage: string read GetDefaultLanguage write SetDefaultLanguage;
    // The running task's language inside WithLanguage, the default one outside.
    class function CurrentLanguage: string; static;
    // Calls Proc with Language as the running task's language (and the tasks it starts).
    class procedure WithLanguage(const Language: string; const Proc: TProc); overload; static;
    class function WithLanguage<T>(const Language: string; const Fn: TFunc<T>): T; overload; static;
    // The first registered language of an Accept-Language header, by quality, or Fallback.
    class function Negotiate(
      const AcceptLanguage: string;
      const Fallback: string = ''
    ): string; static;
    // The OS language tags in preference order, or an empty array if unavailable.
    class function SystemLanguages: TArray<string>; static;
  end;

// The form of a message chosen by N in the current language; untranslated, Singular when N is
// 1 and Plural otherwise. The texts must be string literals (E0782).
function TrN(const Singular, Plural: string; N: Int64): string; overload;
function TrN(const Context, Singular, Plural: string; N: Int64): string; overload;
