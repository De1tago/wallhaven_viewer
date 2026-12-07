# MECHANICS — Wallhaven Viewer (Rust/egui rebuild)

Real values, formulas and rules recovered from the original program
`wallhaven-viewer-portable.exe`, each with the source function and its address.
Nothing is "estimated" unless marked `estimated`. No logos, photos, long text or
code copied; neutral placeholders used for images. All file reads below are
static; **nothing in the original was executed.**

--------------------------------------------------------------------------------
## 0. What was actually done in THIS session (Craft Anything, Deep mode)

**Target opened with `core_target_open`** (original main program; nothing executed):

- `C:\Users\Moshkov\Downloads\wallhaven-viewer-portable.exe`
- kind `pe`, **PE32+ / Windows x86_64**, image base `0x140000000`, **stripped**
- **sha256 `4afe6553be04bed3513047d43950bcf9b6e6b91adf6e6b44761171332470e3a9`**
- **180,973,233 bytes**; `target_id t_4afe6553be04`
- analysis mode `deep`, `clean_room=false`, engine `builtin`, Craft Anything **v0.6.1**, host `windows-x86_64`
- **961 native functions**, **47,002 instructions**, **10,182 basic blocks**,
  **149 imports / 5 libraries**, **2,014 native strings**, 0 exports,
  **24 indirect jumps unresolved**, subsystem `windows-gui`;
  libraries `ADVAPI32.dll, COMCTL32.dll, GDI32.dll, KERNEL32.dll, USER32.dll`;
  toolchain `msvc` (Rich header, strong) + **`pyinstaller`** (archive cookie, strong);
  limitations `stripped_binary`, `indirect_jumps_unresolved`, `static_analysis_only`.

**`native_strings_find`** (complete + case-insensitive; mode literal/regex;
limitation `data_sections_only` — *only strings stored in PE data sections are
searched; absence is not proof*). `mode regex "."` → **total = 2014**.
Searched for **names, settings, messages** (app `wallhaven`, `Wallhaven`,
`wallhaven.cc`, `cc.wallhaven.Viewer`, `Wallhaven Viewer`, `Wallhaven Desktop
Viewer`, `wallhaven-viewer`, `config.ini`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`,
`XDG_DOWNLOAD_DIR`, app `Settings`, `api_key`, `download_path`, `columns`,
`last_query`, `cat_general`, `cat_anime`, `cat_people`, `purity_sfw`,
`purity_sketchy`, `purity_nsfw`, `sort_index`, `resolution_index`,
`ratio_index`, `copy_to_gnome_backgrounds`, `sorting`
(`relevance/random/date_added/views/favorites/toplist/hot`), `1920x1080`,
`16x9`, `16x10`, `favorites`, `favourites`, Russian UI messages, `QML`,
`PySide6`, `PYZ`, `PyMarshal`, `Marshal`, `__main__`, `python314`, `_MEIPASS`,
`PyInstallerOnefileHiddenWindow`, …). Re-measured in this session:
`total=2014`, `strings_with_references=929`, **`referencing_function_count=100`**.

- **App-level names/settings/messages are NOT native.** All app strings above
  returned **0 matches**.
- `SystemParametersInfoW` → **1** match, `.rdata` @ **0x14004182e** (USER32
  import; `references=[]`; **not inside any known function**;
  `native_function_find 0x14004182e` → `not_found` "not in executable code";
  **absence is not proof**; `native_call_path_find` SystemParametersInfoW from
  `sub_140001000` → `not_reached`, `goal.import=true`, "142 indirect calls not
  followed"). The app reaches Win32 wallpaper setting at runtime via Python
  `ctypes.windll.user32.SystemParametersInfoW`, not a static call in this binary.
- `Settings` → **1** match `.rsrc` @ **0x140055910**: embedded **Win32 manifest**
  (`requestedExecutionLevel asInvoker`, `longPathAware=true`, common-controls
  `Microsoft.Windows.Common-Controls 6.0.0.0`, supportedOS; **no app setting**;
  no references).
- **PyInstaller / bootloader strings** in `.rdata`, referenced by native
  functions (followed): `PYINSTALLER_SUPPRESS_SPLASH_SCREEN`,
  `PYINSTALLER_RESET_ENVIRONMENT`, `PYINSTALLER_STRICT_UNPACK_MODE`, `Could not
  load PyInstaller's embedded PKG archive…`, `_pyinstaller_pyz`, `PYZ archive
  entry not found in the TOC!`, `__main__`→`Could not get __main__ module.`,
  `Failed to unmarshal code object for %s`, `Failed to unmarshal code object for
  module %s!`, `PyMarshal_ReadObjectFromString`, `PyMarshal` CPython symbols,
  `_MEIPASS`, `_internal`, `python314.dll`, `VCRUNTIME140.dll`,
  `VCRUNTIME140_1.dll`, `pyi-*`, `_PYI_*`, `PYI_PATH_MAX=0x1000`, zlib inflate
  `1.3.2`, `LoadLibrary`, `GetProcAddress`, `SetDllDirectoryW`, `__scrt`/CRT.
- `native_strings_browse` (ASCII/UTF-8/UTF-16 in data sections; `references`
  counts uses) paged; consistent with above.

**References followed** (`native_function_references_list` incoming + `native_function_find`, then `native_function_pseudocode` on **every** match):

- **100** native functions reference any native string + **`entry`@0x14000e310**
  + **`sub_140001000`@0x140001000** + `sub_140004c30`@0x140004c30 +
  `sub_14000a650`@0x14000a650 + `sub_14000e5a0`@0x14000e5a0 +
  `sub_14000e190`@0x14000e190 + `sub_1400077b0`@0x1400077b0 +
  `sub_140007900`@0x140007900 + `sub_140001c60`@0x140001c60 +
  `sub_140002590`@0x140002590.
- **`native_function_pseudocode` called on 104 functions; 104 read; 0 failed;
  every result awaited** (nothing dropped).
- A keyword scan of every returned `pseudo_code` for app keys (`wallhaven`,
  `config`, `purity`, `categor`, `sort`, `resolution`, `ratio`, `apikey`,
  `api_key`, `download`, `last_query`, `sort_index`, `columns`, `sfw`,
  `sketchy`, `nsfw`, `wallpaper`, Russian messages, QML/PySide6, …) finds **no
  app mechanics**; only CPython symbol-table/`PyConfig`/`Py_DecRef` false
  positives. engine `clean-room lifter`; honest `structured`/`gotos`/
  `inline_asm`; 961 generated `sub_*` names; 24 `indirect_jumps_unresolved`;
  **absence is not proof.**

--------------------------------------------------------------------------------
## 1. Native addresses in `wallhaven-viewer-portable.exe` (PE32+ x86_64, image base 0x140000000)

| address | name | role |
|---|---|---|
| `0x14000e310` | `entry` | CRT entry; `sub_14000e5a0(); tail sub_14000e190()` |
| `0x14000e5a0` | `sub_14000e5a0` | CRT init |
| `0x14000e190` | `sub_14000e190` | CRT main-init; calls `sub_140001000` @`0x14000e294` |
| `0x140001000` | `sub_140001000` | **WinMain**: `sub_140011638`; `sub_140011640`; tail `sub_140004c30(rbx)`; caller `sub_14000e190`; callee `sub_140004c30` |
| `0x140004c30` | `sub_140004c30` | **PyInstaller `pyi_main`**: PKG archive, `_MEIPASS`, `python314.dll`, `PyMarshal_ReadObjectFromString`, `PyEval_EvalCode`, `__main__`, `_pyi_main_co`; caller `sub_140001000`; ~93 callees |
| `0x140001c60` | `sub_140001c60` | Python-DLL symbol loader; `GetProcAddress` for `Py_DecRef`, `Py_DecodeLocale`, `Py_InitializeFromConfig`, `PyConfig_*`, `PyInitConfig_*`, `PyMarshal_ReadObjectFromString`, `PyEval_EvalCode`, `PyImport_*`, … |
| `0x140004470` | `sub_140004470` | `__main__` module; `Could not get __main__ module.`; `_pyi_main_co` |
| `0x140004513` | `sub_140004513` | `PyMarshal_ReadObjectFromString`; `_pyi_main_co`; `Failed to unmarshal code object for %s` |
| `0x140007686` | `sub_140007686` | `PyMarshal_ReadObjectFromString`; `_MEIPASS`; `Failed to unmarshal code object for module %s!` |
| `0x1400077b0` | `sub_1400077b0` | `_pyinstaller_pyz`, `PYZ archive entry not found in the TOC!`, `Failed to format PYZ archive path and offset`, `Failed to store path to PYZ archive into sys.%s!` |
| `0x140007900` | `sub_140007900` | `PyConfig_*`, `PyConfig_InitIsolatedConfig`, `PyConfig_Read`, `Py_InitializeFromConfig`, `Failed to allocate PyConfig structure!`, `Failed to set program name!` |
| `0x14000a650` | `sub_14000a650` | `PyInstallerOnefileHiddenWindow`, `PyInstaller Onefile Hidden Window` |
| `0x14004182e` | `SystemParametersInfoW` | USER32 import `.rdata`; **no references**; not inside any known function |
| `0x140055910` | `Settings` | `.rsrc` Win32 manifest; no references |
| `0x14002e4e0` | (data) | CPython API function-pointer table used by bootloader |

No native function implements any app mechanic. **Real values/formulas/rules
live in CPython 3.14 bytecode inside PyInstaller `PYZ.pyz`.**

--------------------------------------------------------------------------------
## 1b. Packed Python source map (PyInstaller `pyinstaller` reader; nothing executed)

- `core_packed_files_list` (format `pyinstaller`): **3382 members**, `archive_offset 323584`, **not encrypted**, **Python 3.14** (`python314.dll`, magic `0x0e2b`/`3627`), `pyi-contents-directory _internal`, **PYZ.pyz 471 modules**; `wallhaven-viewer-win.spec`; Breeze `.rcc`; icons. `contains=wallhaven_viewer` → **34 members**.
- `core_packed_files_unpack` `contains=wallhaven_viewer` → **34 written** (`PYZ.pyz.modules/wallhaven_viewer/...`, QML, SVG icons, `app-icon.png`, `breeze-icons.rcc`, `wallhaven-viewer-win.spec`) + separate `__main__`. Nothing executed.
- `formats_bytecode_show`: Python **3.14**, magic `0x0e2b`, then *bytecode isn't decoded* → verified with **Python 3.14.10 `marshal` + `dis`**.

Packed member → source file (Python `co_filename`, `__qualname__`, `co_firstlineno`; packed offset in exe; `__pycache__`-style `.pyc`, 16-byte header then marshalled code; `__main__` = **bare marshalled code, no header**, kind `script`):

| packed member (offset) | source | key functions (`__qualname__` @ `co_firstlineno`) |
|---|---|---|
| `__main__` (350989) | `__main__.py` | `<module>`@1, `choose_ui`@16, `_run_gtk`@37, `_run_qt`@45, `main`@53 |
| `PYZ.pyz.modules/wallhaven_viewer/__init__.pyc` (180459203) | `wallhaven_viewer/__init__.py` | — |
| `PYZ.pyz.modules/wallhaven_viewer/core/api.pyc` (180459706) | `wallhaven_viewer/core/api.py` | `WallhavenAPI`@9/12, `WallhavenAPI.build_search_params`@12, `WallhavenAPI.search_wallpapers`@65, `WallhavenAPI.get_wallpaper_info`@88, `WallhavenAPI.build_wallpaper_url`@116 |
| `PYZ.pyz.modules/wallhaven_viewer/core/config.pyc` (180468682) | `wallhaven_viewer/core/config.py` | `get_config_dir`@12, `get_config_path`@75, `load_settings`@80, `save_settings`@100; `API_URL`, `WALLPAPER_API_URL`, `RESOLUTION_OPTIONS`, `RATIO_OPTIONS`, `SORT_OPTIONS`, `DEFAULT_SETTINGS` |
| `PYZ.pyz.modules/wallhaven_viewer/core/models.pyc` (180471242) | `wallhaven_viewer/core/models.py` | `Tag`@9, `Tag.from_api`@17, `WallpaperItem`@28, `WallpaperItem.from_api`@44, `WallpaperItem.is_downloaded`@70, `SearchMeta`@75, `SearchMeta.from_api`@84, `WallpaperInfo`@96, `WallpaperInfo.from_api`@108 |
| `PYZ.pyz.modules/wallhaven_viewer/core/cache.pyc` (180462920) | `wallhaven_viewer/core/cache.py` | `resolve_path`@12, `get_cache_dir`@69, `get_meta_dir`@89, `get_sidecar_path_for_image`@110, `get_gnome_backgrounds_dir`@129, `extract_wallpaper_id`@156, `get_cache_path`@179, `clean_cache`@203 |
| `PYZ.pyz.modules/wallhaven_viewer/core/wallpaper_setter.pyc` (180475330) | `wallhaven_viewer/core/wallpaper_setter.py` | `wallpaper_portal_available`@13, `_set_via_portal`@34, `_set_gnome`@94, `_set_kde`@109, `_set_xfce`@181, `_set_windows`@191, `set_desktop_wallpaper`@206 |
| `PYZ.pyz.modules/wallhaven_viewer/ui_qt/backend.pyc` (180534388) | `wallhaven_viewer/ui_qt/backend.py` | `WallpaperListModel`@38, `Backend`@113 + all slots (see §4-§8) |
| `PYZ.pyz.modules/wallhaven_viewer/ui_qt/app.pyc` (180527475) | `wallhaven_viewer/ui_qt/app.py` | `_apply_breeze_theme`@36, `WallhavenQtApp`@88, `WallhavenQtApp.run`@142 |
| `wallhaven_viewer/ui_qt/qml/*.qml` | QML | `Main.qml`, `SettingsDialog.qml`, `WallpaperCard.qml`, `FullImageView.qml`, `AboutDialog.qml`, `Chip.qml`, `Segmented.qml`, `AppButton.qml`, `ThemeComboBox.qml`, `icons/*.svg` |
| `PYZ.pyz.modules/wallhaven_viewer/ui_gtk/*.pyc` | GTK4 | **packed but NOT used by this Windows target** (`choose_ui` win32→qt) |

Original app name `Wallhaven Desktop Viewer` (`__main__.main` argparse
`description`); window `Wallhaven Viewer`; org `Wallhaven`; app id
`cc.wallhaven.Viewer`. Frontend actually run on Windows = **Qt6/PySide6 QML**
(`__main__.choose_ui`: `win32→qt`; `WallpaperViewer` GTK only on Linux/KDE
fallback). `sys.platform=='win32'` wallpaper branch = `_set_windows`.

--------------------------------------------------------------------------------
## 2. API — `wallhaven_viewer/core/api.py` + `core/config.py`

**`WallhavenAPI.build_search_params(settings, query, page)`**
`wallhaven_viewer/core/api.py` `WallhavenAPI.build_search_params` `co_firstlineno=12`, packed `PYZ.pyz.modules/wallhaven_viewer/core/api.pyc`@180459706; native no equivalent (Python bytecode). (no native address — see §1)

```
c_gen = '1' if settings.get('cat_general','true').lower()=='true' else '0'      # default 'true'
c_ani = '1' if settings.get('cat_anime','true').lower()=='true' else '0'       # default 'true'
c_peo = '1' if settings.get('cat_people','true').lower()=='true' else '0'      # default 'true'
p_sfw = '1' if settings.get('purity_sfw','true').lower()=='true' else '0'      # default 'true'
api_key = settings.get('api_key','')                                          # default ''
if api_key:                                                                   # truthy
    p_sky = '1' if settings.get('purity_sketchy','false').lower()=='true' else '0'   # default 'false'
    p_nsf = '1' if settings.get('purity_nsfw','false').lower()=='true' else '0'      # default 'false'
else:
    p_sky = '0'; p_nsf = '0'                                                  # forced 0 without API key
sort_idx   = int(settings.get('sort_index','5'))                              # default '5'
sort_modes = ['relevance','random','date_added','views','favorites','toplist','hot']
sorting    = sort_modes[sort_idx] if sort_idx < len(sort_modes) else 'views'  # no negative guard (Python neg index); fallback 'views'
res_idx    = int(settings.get('resolution_index','0'))                        # default '0'
ratio_idx  = int(settings.get('ratio_index','0'))                             # default '0'
selected_res   = RESOLUTION_OPTIONS[res_idx][1]   if res_idx   < len(RESOLUTION_OPTIONS) else ''
selected_ratio = RATIO_OPTIONS[ratio_idx][1]      if ratio_idx < len(RATIO_OPTIONS)      else ''
params = { 'q': query, 'categories': f'{c_gen}{c_ani}{c_peo}',
           'purity': f'{p_sfw}{p_sky}{p_nsf}', 'sorting': sorting, 'page': page }
if selected_res:   params['resolutions'] = selected_res
if selected_ratio: params['ratios']      = selected_ratio
if api_key:        params['apikey']      = api_key
return params
```
(`settings.get(..., 'true').lower()=='true'` — values are **strings** `'true'`/
`'false'`, case-insensitive. `int(...)` on a non-numeric string raises →
`_search_worker` `except Exception` → `(None,None)`. Only `sort_idx < len`
checked, **no negative check**; Python negative indexing otherwise.)

**`WallhavenAPI.search_wallpapers(query, page, settings, timeout=10)`**
`wallhaven_viewer/core/api.py` `WallhavenAPI.search_wallpapers` `co_firstlineno=65`:
```
params = build_search_params(settings, query, page)
resp = requests.get(API_URL, params=params, timeout=timeout); resp.raise_for_status()
json_data = resp.json()
return (json_data.get('data', []), json_data.get('meta', {}))     # (data, meta)
except Exception: return (None, None)                              # any error -> (None, None)
```

**`WallhavenAPI.get_wallpaper_info(wallpaper_id, timeout=5)`**
`wallhaven_viewer/core/api.py` `WallhavenAPI.get_wallpaper_info` `co_firstlineno=88`:
```
info_url = f'{WALLPAPER_API_URL}/{wallpaper_id}'
resp = requests.get(info_url, timeout=timeout); resp.raise_for_status()
j = resp.json()
data = j.get('data') if isinstance(j, dict) else None
if not data: return None
return data                                                        # RAW dict (not WallpaperInfo.from_api)
except Exception: return None
```

**`WallhavenAPI.build_wallpaper_url(wallpaper_id, extension='jpg')`**
`wallhaven_viewer/core/api.py` `WallhavenAPI.build_wallpaper_url` `co_firstlineno=116`:
```
return 'https://w.wallhaven.cc/full/' + wallpaper_id[0:2] + '/wallhaven-' + wallpaper_id + '.' + extension
```
`wallpaper_id[0:2]` = first two **characters**; short ids safe. Default `extension='jpg'`.

**Endpoints** (`wallhaven_viewer/core/config.py`, module-level):
- `API_URL = 'https://wallhaven.cc/api/v1/search'`
- `WALLPAPER_API_URL = 'https://wallhaven.cc/api/v1/w'`
- wallpaper page `openInBrowser`: `'https://wallhaven.cc/w/' + id` (`Backend.openInBrowser`@685)

**Timeouts**: search `timeout=10`; `get_wallpaper_info` `timeout=5`; `_write_sidecar`→`get_wallpaper_info(timeout=5)`; `loadTags`→`get_wallpaper_info(timeout=10)`; `saveTo`→`requests.get(timeout=60)`; `get_cache` thumbnails `timeout=10` (`SEARCH_TIMEOUT_SECS` in rebuild); Linux portal `timeout=2`.

**`RESOLUTION_OPTIONS`** (8; `(label, api_value)`; `core/config.py`; first `'Любое'`):
```
('Любое',''), ('1024x768 (XGA)','1024x768'), ('1280x720 (HD)','1280x720'),
('1920x1080 (FHD)','1920x1080'), ('2560x1440 (QHD)','2560x1440'),
('3840x2160 (4K)','3840x2160'), ('5120x2880 (5K)','5120x2880'), ('7680x4320 (8K)','7680x4320')
```
**`RATIO_OPTIONS`** (7; label `:` vs API `x`):
```
('Любое',''), ('16:9','16x9'), ('16:10','16x10'), ('4:3','4x3'), ('5:4','5x4'), ('21:9','21x9'), ('32:9','32x9')
```
**`SORT_OPTIONS`** (labels; `core/config.py`): `Relevance, Random, Date Added, Views, Favorites, Toplist, Hot`.
**`sort_modes`** (API; `core/api.py`): `relevance, random, date_added, views, favorites, toplist, hot`. default `sort_index=5`→`toplist`. `sorting` fallback `'views'`.

--------------------------------------------------------------------------------
## 3. Models — `wallhaven_viewer/core/models.py`

`Tag` @9; `Tag.from_api`@17; `WallpaperItem`@28; `WallpaperItem.from_api`@44; `WallpaperItem.is_downloaded`@70; `SearchMeta`@75; `SearchMeta.from_api`@84; `WallpaperInfo`@96; `WallpaperInfo.from_api`@108. (`@dataclass`.)

**`Tag.from_api(raw)`**: if `isinstance(raw,dict)`: `name=str(raw.get('name',''))`, `slug=str(raw.get('slug',''))`, `namespace=raw.get('namespace')`; else `name=str(raw)`. 

**`WallpaperItem`** fields `wallpaper_id, thumb_url, full_url, path, extension, resolution, width, height, colors, tags, local_path`. defaults `''/0/[]/None`. **`WallpaperItem.from_api(raw)`** (wrapped `try/except Exception→None`):
```
w_id = raw.get('id');  if not w_id: return None
thumbs = raw.get('thumbs') or {}
thumb  = thumbs.get('large') or thumbs.get('original') or ''
full   = raw.get('path') or ''
if not thumb or not full: return None                 # BOTH required (truthy)
wallpaper_id = w_id
thumb_url = thumb; full_url = full
path      = raw.get('url','')
extension = raw.get('file_type','').replace('image/','')
resolution= raw.get('resolution','')
width     = int(raw.get('dimension_x') or 0); height = int(raw.get('dimension_y') or 0)
colors    = raw.get('colors') or []                   # raw list
tags      = [Tag.from_api(t) for t in (raw.get('tags') or [])]
```
`is_downloaded`: `bool(local_path) and os.path.exists(local_path)`. **`WallpaperItem.local_path`** set by backend from `downloaded_files[wallpaper_id]`.

**`SearchMeta`** `current_page=1,last_page=1,total=0,seed=''`. **`SearchMeta.from_api(raw)`** (NOTE: `_search_worker` actually reads **raw** `meta`, not `SearchMeta.from_api`; both verified):
```
if not isinstance(raw, dict): return cls()
current_page=int(raw.get('current_page') or 1); last_page=int(raw.get('last_page') or 1)
total=int(raw.get('total') or 0); seed=str(raw.get('seed') or '')
```
**`_search_worker` `last_page`/`has_more`**: `last_page = (meta or {}).get('last_page', 1) if meta else 1`; `has_more = bool(items) and page < last_page`. (`page` starts 1; `loadMore` increments before request.)

**`WallpaperInfo`** `wallpaper_id,resolution,file_size,views,favorites,uploader,tags`. **`WallpaperInfo.from_api(raw)`** (`try/except→None`):
```
if not isinstance(raw, dict): return None
uploader = raw.get('uploaded_by') or raw.get('uploader') or (raw.get('user') or {}).get('username') or ''
wallpaper_id=str(raw.get('id','')); resolution=str(raw.get('resolution',''))
file_size=int(raw.get('file_size') or 0); views=int(raw.get('views') or 0)
favorites=int(raw.get('favorites') or raw.get('favourites') or 0)   # 'favorites' OR 'favourites'; falsy(0/None)->try other
uploader=str(uploader); tags=[Tag.from_api(t) for t in (raw.get('tags') or [])]
```
**BUT** `_write_sidecar` uses **`WallhavenAPI.get_wallpaper_info` RAW dict**, NOT `WallpaperInfo.from_api` (see §6).

--------------------------------------------------------------------------------
## 4. Settings — `wallhaven_viewer/core/config.py` + `ui_qt/backend.py`

**`DEFAULT_SETTINGS`** (14 keys; `core/config.py`; `Backend.__init__` loads via `load_settings`):
```
api_key=''  download_path=''  columns='4'  last_query=''
cat_general='true'  cat_anime='true'  cat_people='true'
purity_sfw='true'  purity_sketchy='false'  purity_nsfw='false'
sort_index='5'  resolution_index='0'  ratio_index='0'
copy_to_gnome_backgrounds='false'
```
Strings `'true'/'false'`. Bool read: `settings.get(k, default).lower()=='true'`.

**`get_config_dir()`**: `base = os.environ.get('XDG_CONFIG_HOME') or os.path.join(os.path.expanduser('~'),'.config')`; `config_dir=base+'wallhaven-viewer'`; `os.makedirs(...,exist_ok=True)`. **`get_config_path()`** = `config_dir + 'config.ini'`. **`load_settings()`**: `configparser.ConfigParser`; `read(config_path)`; `settings=DEFAULT_SETTINGS.copy()`; `if 'Settings' in config: for key in settings: if key in config['Settings']: settings[key]=config['Settings'][key]`. **`save_settings()`**: section `'Settings'`; only keys in `DEFAULT_SETTINGS`; `open(path,'w')`. `Backend._persist` wraps `save_settings` in `try/except`. (Rebuild maps `XDG_CONFIG_HOME`/`HOME`/`USERPROFILE`.)

**Qt `Backend` properties** (`wallhaven_viewer/ui_qt/backend.py` `Backend`@113; persist `_persist`@172; `_effective_settings`@178 = `{**_settings, **get_current_search_state()}`; `get_current_search_state`@181 → `last_query,cat_general,cat_anime,cat_people,purity_sfw,purity_sketchy,purity_nsfw,sort_index,resolution_index,ratio_index`, bools→`str(x).lower()`, ints→`str(int)`):

- `columns` get@219 `int(_settings.get('columns',4))`; set@223 `_settings['columns']=str(int(value))`. **No clamp in backend.** QML SpinBox `from=2 to=10`; grid `max(2, columns)`. `DEFAULT columns='4'`. (Rebuild stores string, `int`, invalid→4, grid `max(2,..)`, saved clamp `2..10`.)
- `query` get@229/set@233; `sortIndex` get@238 `int(...,5)`/set@242 `str(int)`; `resolutionIndex` get@248 `int(...,0)`/set@252; `ratioIndex` get@258 `int(...,0)`/set@262.
- `catGeneral`@268/272 `...get('cat_general','true').lower()=='true'`, store `'true'/'false'`; `catAnime`@278/282; `catPeople`@288/292; `puritySfw`@298/302 `...('purity_sfw','true')...`.
- `puritySketchy`@308/312: `...('purity_sketchy','false').lower()=='true'`; **setter `api_key=_settings.get('api_key',''); if value and not api_key: emit infoMessage 'Для Sketchy-контента нужен API-ключ (Настройки)'; emit puritySketchyChanged; return`** (revert, no persist); else `_settings['purity_sketchy']='true' if value else 'false'` + `_persist` + `puritySketchyChanged`. 
- `purityNsfw`@323/327 same with `'Для NSFW-контента нужен API-ключ (Настройки)'`. (Note: `build_search_params` independently **forces p_sky/p_nsf=0 without api_key**.)
- `apiKey` get@338 `_settings.get('api_key','')`; set@342 **`value.strip()`**; `downloadPath` get@348 `_settings.get('download_path','')`; set@352 `_normalize_path(value)`.
- `downloadedMode`@374/378; `hasMore`@383; `isDark`@387.
- `api_key` truthy check for sketchy/nsfw uses `_settings.get('api_key','')` (setter `apiKey` already strips).

**`Backend._normalize_path(path)`** `wallhaven_viewer/ui_qt/backend.py`@359:
```
path = (path or '').strip()
if not path: return ''
if path.startswith('file://'): path = path[7:]
if len(path) > 2 and path[0]=='/' and path[2]==':': path = path[1:]   # /C:/... -> C:/...  (no alpha check)
return path
```

--------------------------------------------------------------------------------
## 5. Search + pagination — `wallhaven_viewer/ui_qt/backend.py`

- **`Backend.search(query)`**@466: `_query=query.strip()`; `_settings['last_query']=_query`; `_persist()`; `_page=1`; `_has_more=True`; emit `hasMoreChanged`,`searchStarted`; `_loading=True`; if `_downloaded_mode`→`_load_downloaded_items()`; else `Thread(_search_worker, (_query,1,_effective_settings(),True), daemon=True)`.
- **`Backend.loadMore()`**@488: `if _loading or not _has_more or _downloaded_mode: return`; `_page+=1`; `_loading=True`; emit `searchStarted`; `Thread(_search_worker, (_query,_page,_effective_settings(),False), daemon=True)`. Infinite scroll. Main.qml `maybeLoadMore`: `if (!hasMore||loading) return; if (grid.contentHeight <= grid.height+4 && grid.count>0) backend.loadMore()`. `grid.atYEnd`→`loadMore`. 
- **`_search_worker(query,page,settings,reset)`**@503: `try: data,meta = WallhavenAPI.search_wallpapers(query,page,settings) except Exception: data=meta=None`; `if data is None: _search_done(reset,[],False) [+ reset→clear + infoMessage 'Ошибка загрузки: проверьте подключение к интернету']; _search_done(False,[],False)`. else `items=[WallpaperItem.from_api(r) for r in data if ...]`; `item.local_path = downloaded_files.get(item.wallpaper_id)`; `last_page=(meta or {}).get('last_page',1) if meta else 1`; `has_more=bool(items) and page<last_page`; `if reset and not items: infoMessage 'Ничего не найдено'`; `_search_done(reset,items,has_more)`. Search `timeout=10`.
- **`_on_search_done(reset,items,has_more)`**@543: `reset? set_items : append_items`; `_has_more=has_more`; `_loading=False`; `hasMoreChanged`; `searchFinished`.
- `WallpaperListModel`@38 roles `WallpaperId,Thumb,FullUrl,LocalPath,LocalUrl` (`localUrl = Path(local_path).as_uri() if local_path else ''` in `refresh_local_paths`; `data` LocalUrl); `refresh_local_paths`@98.
- Initial search `QTimer.singleShot(0, ...backend.search(backend.query))` (app.py@291); `_query` initial `_settings.get('last_query','')`.

--------------------------------------------------------------------------------
## 6. Download + sidecar — `saveTo`, `_write_sidecar`, `scan_downloaded`, `_default_download_dir`

**`saveTo(url, wallpaper_id, destination='')`** `wallhaven_viewer/ui_qt/backend.py`@554 + `saveTo.worker`@558; `Thread(daemon=True)`; emits `saved(path,error)`. `requests.get(url, timeout=60)`, `raise_for_status`, write **`'wb'`**. Original `_fetch_image_bytes`... uses `requests`.
- if `destination and destination.strip()`: `local_path = _normalize_path(destination)`.
- else: `basename = url.rsplit('/',1)[-1]`; `if not basename or '.' not in basename: ext = (url.rsplit('.',1)[-1].lower() if '.' in url else 'jpg'); if ext not in ('jpg','jpeg','png'): ext='jpg'; basename=f'{wallpaper_id}.{ext}'`. `download_path = _normalize_path(_settings.get('download_path',''))`; `if not download_path: download_path=_default_download_dir()`; `os.makedirs(download_path,exist_ok=True)`; `local_path=os.path.join(download_path,basename)`.
- `_write_sidecar(local_path, wallpaper_id)`; `scan_downloaded()`; `saved.emit(local_path,'')`. `except Exception as e: saved.emit('', str(e))`. 

**`_write_sidecar(image_path, wallpaper_id)`**@617; `except→None`; uses **RAW `info`** from `WallhavenAPI.get_wallpaper_info(wallpaper_id, timeout=5)`; `if not info: return None`; `sidecar=get_sidecar_path_for_image(image_path)`; `if not sidecar: return None`:
```
tags = [t.get('name') if isinstance(t,dict) else str(t) for t in (info.get('tags') or [])]
file_size = info.get('file_size') or 0
try: size_str = f'{float(file_size)/1048576:.2f} MB'        # divisor 1048576 = 1024*1024; '.2f'; ' MB'
except Exception: size_str = str(file_size)
meta = { 'size': size_str,
         'uploader': info.get('uploaded_by') or info.get('uploader') or '',
         'views': info.get('views'),
         'favorites': info.get('favorites') or info.get('favourites'),     # no int(); raw
         'resolution': info.get('resolution') }
json.dump({'meta': meta, 'tags': tags}, open(sidecar,'w',encoding='utf-8'),
          ensure_ascii=False, indent=2)
```
**`_default_download_dir()`**@598: `candidates=[XDG_DOWNLOAD_DIR?]; + ~/Downloads, ~/Загрузки, ~/Documents, ~/Документы; first c.is_dir() → str(c/'Wallhaven'); else str(Path.home()/'Wallhaven')`. 

**`scan_downloaded()`**@203: reset `downloaded_files={}`; `download_path=_normalize_path(settings.get('download_path','')) or _default_download_dir()`; `if isdir: for ext in ('*.jpg','*.jpeg','*.png'): for file in glob(join(download_path,ext)): w_id=extract_wallpaper_id(basename(file)); if w_id: downloaded_files[w_id]=file`; `_model.refresh_local_paths(downloaded_files)`. `_load_downloaded_items`@530: sorted `downloaded_files.items()`; `WallpaperItem(wallpaper_id=w_id, thumb_url=Path(local_path).as_uri(), full_url=WallhavenAPI.build_wallpaper_url(w_id), local_path=local_path)`; `_search_done(True,items,False)`. (`build_wallpaper_url(w_id)` default `extension='jpg'`.)

--------------------------------------------------------------------------------
## 7. Cache — `wallhaven_viewer/core/cache.py`

- `get_cache_dir()`@69: `base=os.environ.get('XDG_CACHE_HOME') or ~/.cache`; `cache_dir=base+'wallhaven_viewer_cache'`; `os.makedirs`; `except OSError: print + return None`. `get_meta_dir()`@89 `cache_dir+'meta'`, `makedirs(exist_ok=True)`, `except→None`.
- `get_sidecar_path_for_image(image_path)`@110: `key=sha256(os.path.abspath(image_path).encode('utf-8')).hexdigest()`; `os.path.join(meta_dir, key + '.json')`.
- `get_cache_path(thumb_url, cache_dir=None)`@179: `if not thumb_url return None`; `cache_dir=cache_dir or get_cache_dir()`; `if not cache_dir return None`; `filename=thumb_url.split('/')[-1]`; `os.path.join(cache_dir, filename)`. Thumbnail cache `cache:true` (`SEARCH_TIMEOUT_SECS`).
- `extract_wallpaper_id(filename)`@156: `name=filename.split('.')[0]`; `for prefix in ('wallhaven-','full-','w-','wh-'): if name.startswith(prefix): name=name[len(prefix):]`; `return name`. (strips chained prefixes; no `break`.)
- `clean_cache(max_age_days=7, max_total_mb=300)`@203; called `clean_cache(7,300)` from `Backend._cleanup_cache_async`@195 in daemon thread at startup; `except→None`; **no return**: 
  `cache_dir=get_cache_dir(); if not cache_dir return None; import time; now=time.time(); max_age=max_age_days*24*60*60; max_total_bytes=max_total_mb*1024*1024 if max_total_mb else None`; `files=[]` (`os.listdir`, `os.path.isfile`, `os.stat` `st_mtime/st_size`, `removed=False`, `except→skip`); `for f: if now - f['mtime'] > max_age: os.remove(f['path']); f['removed']=True`; `remaining=[f for f in files if not f['removed']]; total=sum(f['size']); if max_total_bytes and total>max_total_bytes: remaining.sort(key=lambda f:f['mtime']); for f: os.remove(f['path']); total-=f['size']; if total<=max_total_bytes: break`. **defaults 7 days / 300 MB; `max_age=86400*7`; `1024*1024`.** `_cleanup_cache_async` calls `clean_cache(7, 300)`.
- `resolve_path(filename)`@12 (resource lookup; not app mechanic). `get_gnome_backgrounds_dir`@129. (`copy_to_gnome_backgrounds` read but **not used** on this Windows/Qt target.)

--------------------------------------------------------------------------------
## 8. Set wallpaper — `wallhaven_viewer/core/wallpaper_setter.py` + `_set_windows`

**`set_desktop_wallpaper(image_path)`**@206: `image_path=os.path.abspath(image_path)`; `if not os.path.exists(image_path): return False`; `sys.platform=='win32'`→`_set_windows`; `linux`→KDE `_set_kde`→`_set_via_portal`→GNOME/CINNAMON `_set_gnome`→`_set_xfce`→portal; `except→False`. 

**`_set_windows(image_path)`** `wallhaven_viewer/core/wallpaper_setter.py`@191:
```
import ctypes
SPI_SETDESKWALLPAPER = 20        # 0x14
SPIF_UPDATEINIFILE   = 1         # 0x01
SPIF_SENDCHANGE      = 2         # 0x02
return bool( ctypes.windll.user32.SystemParametersInfoW(
        SPI_SETDESKWALLPAPER, 0, image_path, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE ) )   # (20, 0, path, 0x01|0x02)
```
**Win32 import `SystemParametersInfoW`** `wallhaven-viewer-portable.exe` `.rdata` **@0x14004182e** (`native_strings_find`; no static caller; reached via `ctypes` at runtime). Linux fallbacks recorded (not used on Windows). 

**`Backend.setWallpaper(local_path)`**@651 + `setWallpaper.worker`@658:
```
if not local_path or not os.path.exists(local_path):
    wallpaperSet.emit('Нет локального файла — сначала сохраните обои'); return        # em-dash '—'
Thread(worker, daemon=True).start()
worker:
  try:
      if set_desktop_wallpaper(local_path): wallpaperSet.emit('Установлено успешно')
      else:                                wallpaperSet.emit('Не удалось установить обои: нет портала или поддерживаемого окружения')
  except Exception as e:                   wallpaperSet.emit('Ошибка установки обоев: ' + f'{e}')
```
**Messages (exact)**: `Установлено успешно`; `Не удалось установить обои: нет портала или поддерживаемого окружения`; `Ошибка установки обоев: `; `Нет локального файла — сначала сохраните обои`. 

--------------------------------------------------------------------------------
## 9. Tags — `Backend.loadTags`, `Tag`, `searchByTag`, `WallpaperInfo`

- **`Backend.loadTags(wallpaper_id)`**@695 + `worker`@698: `Thread(daemon=True)`; `info=WallhavenAPI.get_wallpaper_info(wallpaper_id, timeout=10)`; `names=[t['name'] for t in (info or {}).get('tags',[])]`; emit `tagsLoaded`. `except→ tags=[]`. 
- **`Backend.searchByTag(tag)`**@713: `tag=tag.strip(); if not tag return; closeFull(); self.search(tag)`. 
- `WallpaperInfo` `tags`→`Tag.from_api`. `Tag.slug`, `Tag.namespace`. 

--------------------------------------------------------------------------------
## 10. UI / layout / theme (original Qt6 QML `wallhaven_viewer/ui_qt/qml/*`, `ui_qt/app.py`, `core/wallpaper_setter`)

- `Main.qml` (packed `wallhaven_viewer/ui_qt/qml/Main.qml`): `width=1200 height=850 title='Wallhaven Viewer'`. `maybeLoadMore` +`4`. `atYEnd→loadMore`. `infoTimer interval=5000`. `QTimer.singleShot(0,…search(query))`. burger `menuButton` icon `icons/menu.svg` `Меню` → `Настройки`(`icons/settings.svg`) / `О программе`(`icons/about.svg`) `implicitWidth=190 implicitHeight=34`. `no results 'Нет результатов'`. search `placeholder 'Поиск обоев (например, cyberpunk)…'`. icons `icons/{refresh,download,search,clear,menu,settings,about}.svg`. `_normalize_path` + `_default_download_dir`. 
- **`Main.qml` grid**: `columns=Math.max(2, backend.columns)`; `cellWidth=Math.floor(width/columns)`; `cellHeight=Math.floor(cellWidth*0.7)`. `WallpaperCard` margins `6`, radius `12`, card `#ececec`/`#272b2f`, downloaded `#2ecc71`, `Image.PreserveAspectCrop`, `cache:true`, `localPath?localUrl:thumb`. 
- `SettingsDialog.qml`: `title 'Настройки'` `480x360` margins `20` spacing `14`. `API Ключ (для NSFW/Sketchy):` placeholder `Вставьте ключ из wallhaven.cc`. `Папка для сохранения:` placeholder `Не выбрана (по умолчанию: Загрузки/Wallhaven)`. `Обзор…` `96x36`→`backend.browseFolder()` title `Выберите папку для сохранения`. `Очистить` `96x36`. `Колонок в сетке:` SpinBox `from=2 to=10`. `Отмена`/`Сохранить` `100x36`. `save()`: `backend.apiKey`, `backend.downloadPath`, `backend.columns`. (`downloadPath` setter `_normalize_path`; onDownloadPathChanged→doSearch.) 
- `AboutDialog.qml`: `О программе` `420x280`; `Wallhaven Viewer`; `Просмотр и скачивание обоев с wallhaven.cc`; **`Версия 5.0.0`**; `© 2026 Wallhaven Viewer`; `Закрыть`; app icon `icons/app-icon.png` `96x96`. (Rebuild: neutral `W` placeholder, no logo copied.) 
- `FullImageView.qml`: `Wallhaven — ID: {id}` `1000x700` min `400x300`; `PreserveAspectFit` on dark `#111`; `Сохранить`, `Установить обои`, `Открыть на сайте`, `Закрыть`; `saved→scan_downloaded`. 
- **Breeze** (`ui_qt/app.py` `_apply_breeze_theme`@36, `WallhavenQtApp.run`@142; `app_id cc.wallhaven.Viewer`, name `Wallhaven Viewer`, org `Wallhaven`, `QT_QUICK_CONTROLS_STYLE=Fusion`, `WALLHAVEN_QT_STYLE`, `WALLHAVEN_SYSTEM_THEME=1`): 
  LIGHT `window #eff0f1 base #fcfcfc text #31363b border #c4c8cb placeholder #626d73 accent #3daee9 highlighted #fcfcfc content(cContent) #e7eaec`; DARK `window #31363b base #1d2023 text #eff0f1 border #54585b placeholder #8a9095 accent #3daee9 highlighted #fcfcfc content #232629`; card `#ececec/#272b2f`; downloaded `#2ecc71`; fullview `#111`; `Qt.darker/lighter` 1.04/1.06/1.2. `isDark` from `Qt.styleHints().colorScheme()` + `_system_dark_gnome`. 
- `Chip` `implicitHeight=34`, `font.pixelSize=12`, radius `4`; `AppButton` radius `4` `font 13`. `Segmented`. `_load_breeze_icons` `breeze-icons.rcc`. 
- `__main__.py` `main()`: argparse `Wallhaven Desktop Viewer`, `--ui {gtk,qt}`, `choose_ui`(`win32→qt`,`KDE→qt`,else gtk), `_run_qt`→`WallhavenQtApp.run`, fallback `Ошибка…`. `sys.platform` strings. 

--------------------------------------------------------------------------------
## 11. Rebuild mapping (this Rust/egui app; `app/src/*.rs`)

- `api.rs`: `API_URL`, `WALLPAPER_API_URL`, `SORT_OPTIONS`, `SORT_MODES`, `SORTING_FALLBACK='views'`, `DEFAULT_SORT_INDEX=5`, `RESOLUTION_OPTIONS`, `RATIO_OPTIONS`, `build_search_params` (exact formula), `search_wallpapers`, `get_wallpaper_info`, `build_wallpaper_url` (`id[0:2]`, `WALLPAPER_URL_DEFAULT_EXTENSION='jpg'`), `WALLHAVEN_PAGE_URL`, `SEARCH_TIMEOUT_SECS=10`, `INFO_TIMEOUT_SECS=5`, `INFO_LOAD_TIMEOUT_SECS=10`, `DOWNLOAD_TIMEOUT_SECS=60`.
- `models.rs`: `Tag`, `WallpaperItem::from_json` (`id`, `thumbs.large|original`, `path`, `file_type.replace('image/','')`, `resolution`, `dimension_x/y int or 0`, `colors`, `tags`, both thumb+full required, `except→None`), `is_downloaded`, `SearchMeta::from_json`, `WallpaperInfo::from_json` (`uploaded_by|uploader|user.username`, `favorites|favourites`, …), `local_uri`.
- `settings.rs`: `DEFAULT_SETTINGS`-equivalent `Settings::default`, `SETTINGS_SECTION='Settings'`, `CONFIG_DIR_NAME='wallhaven-viewer'`, `CONFIG_FILE_NAME='config.ini'`, `XDG_CONFIG_HOME`, `load_settings/save_settings`, `normalize_path`, `columns_num`, `MIN_SETTING_COLUMNS=2/MAX=10` (`layout`).
- `cache.rs`: `CACHE_DIR_NAME`, `CACHE_MAX_AGE_DAYS=7`, `CACHE_MAX_TOTAL_MB=300`, `cache_dir/meta_dir`, `sidecar_path_for_image` (`sha256(abspath).json`), `cache_path_for_url`, `extract_wallpaper_id`, `ID_PREFIXES`, `clean_cache`, `default_download_dir`, `is_image_ext`.
- `wallpaper.rs`: `write_sidecar` (`1048576`, `.2f`, ` MB`, `meta`+`tags`, `size`, `uploader`, `views`, `favorites`, `resolution`, `ensure_ascii=false`, `indent=2`, `favorites|favourites`, `uploaded_by|uploader`), `set_desktop_wallpaper`, Windows `SPI_SETDESKWALLPAPER=20`, `SPIF_UPDATEINIFILE=0x01`, `SPIF_SENDCHANGE=0x02`, `SystemParametersInfoW`, `open_in_browser`, `WALLHAVEN_PAGE_URL`.
- `app.rs`: `Backend`-equivalent; `_query`; `_page=1`; `_has_more`; `_loading`; `_downloaded_mode`; `_effective_settings`; `search`; `load_more`; `has_more = !items.is_empty() && page < last_page`; `_search_worker`; `_on_search_done`; `scan_downloaded` (`*.jpg/*.jpeg/*.png`, `extract_wallpaper_id`, non-recursive, sorted); `_load_downloaded_items`; `save_to`; `set_wallpaper`; `set_purity_sketchy/nsfw`; `open_in_browser`; `search_by_tag`; `_normalize_path`; `_default_download_dir`; `_write_sidecar`; `_cleanup_cache_async`.
- `layout.rs`/`theme.rs`/`widgets.rs`/`icons.rs`: window `1200x850`, `CARD_MARGIN=6`, `CARD_RADIUS=12`, `CARD_ASPECT=0.7`, `MIN_COLUMNS=2`, `DEFAULT_COLUMNS=4`, `cellWidth=floor(w/max(2,columns))`, `cellHeight=floor(cellWidth*0.7)`, `INFO_MESSAGE_SECS=5`, Breeze palettes, `ACCENT_DOWNLOADED=#2ecc71`, `FULL_VIEW_DARK=#111`, `app_id cc.wallhaven.Viewer`, `Wallhaven Viewer`, original SVG icons re-rendered (no logo/photo copied), `Версия 5.0.0`.
- `main.rs`: `Wallhaven Viewer`, `--screenshot <path>` (Craft Anything requirement; **not** in original), `--screenshot=...`, ~120 frames, `SCREENSHOT_FRAMES` `estimated`, no original `--ui` GTK.
- `events.rs`: channel events.

--------------------------------------------------------------------------------
## 12. Honest divergences / notes (rebuild vs original)

- **PyInstaller native shell carries no app mechanics.** Real values/formulas/rules = CPython 3.14 marshalled bytecode in `PYZ.pyz`; recovered via `core_packed_files_unpack` + `formats_bytecode_show` + `py-3.14 marshal+dis`. `native_function_pseudocode` cannot decode Python bytecode.
- Original target is Qt6/PySide6 QML on Windows; **GTK4 packed but not used** (`wallhaven-viewer-win.spec`, `choose_ui` win32→qt). Rebuild = Rust/egui; Breeze colors/labels/messages preserved; exact pixel parity `unknown`.
- `SystemParametersInfoW` has **no static caller** (`references=[]`, `not_reached`, `absence is not proof`); original uses `ctypes`. Rebuild calls `SystemParametersInfoW` directly on Windows (`cfg(windows)`); honest non-Windows fallback (GNOME/KDE) `unknown`, never faked.
- Original `int()`/Python truthiness/`or`-fallback/negative-indexing/`IndexError→(None,None)`, `str()`, `.lower()` strictness vs rebuild leniency (`unwrap_or(default)`, `json_int`, `.trim()`, no negative-index); `int(settings.get('sort_index','5'))` no guard vs rebuild `parse().unwrap_or(DEFAULT_SORT_INDEX)`; `int(settings.get('columns',4))` no clamp + QML 2..10 vs rebuild clamp `2..10`. 
- `SearchMeta` exists (`SearchMeta.from_api`) but `_search_worker` reads **raw `meta`** `(meta or {}).get('last_page',1)`. `_write_sidecar` uses **raw `info`**, not `WallpaperInfo.from_api`. 
- `_write_sidecar` `meta.favorites`/`views` raw (no `int()`); `size` `.2f MB`. 
- `_load_downloaded_items` `thumb_url=Path(local_path).as_uri()`. Rebuild uses `file://`-style local URI; image loader reads local file. 
- `copy_to_gnome_backgrounds` default `'false'`, persisted, but `_set_gnome` copy-to-gnome path not exercised on Windows Qt target; rebuild keeps setting, honest non-Windows `unknown`. 
- `_set_windows` passes **`image_path` as given (`os.path.abspath`)** — original `set_desktop_wallpaper` abspaths. 
- `Нет локального файла — сначала сохраните обои` em-dash `—`. 
- Original `wallpaperSet` info vs `_search_worker` `infoMessage`. 
- `screenshot`/`--screenshot`, `saved_remote_*`, token guard = rebuild/harness specifics `estimated`. 
- Exact QML `Qt.darker/lighter`, shadows, motion `unknown`; neutral placeholder not app logo; no logos/photos copied; no code copied; **not** runtime-measured (`mechanics check` cannot verify runtime behavior). 
- Console renders UTF-8 as mojibake on this Windows box; **files are UTF-8**. `python` is broken WindowsApps stub; use `py -3.14`. Native strings only in PE data sections. `native_function_pseudocode` no app values. 24 indirect calls not followed; absence not proof. `_MEIPASS`/`_internal`. `formats_bytecode_show` `header_only` for Python bytecode. 

--------------------------------------------------------------------------------
## 13. Exact user-visible strings (verified UTF-8)

`Wallhaven Viewer`, `Wallhaven`, `Wallhaven Desktop Viewer`, `Wallhaven — ID: {id}`, `О программе`, `Настройки`, `Сохранить`, `Отмена`, `Очистить`, `Обзор…`, `Выберите папку для сохранения`, `Колонок в сетке:`, `API Ключ (для NSFW/Sketchy):`, `Вставьте ключ из wallhaven.cc`, `Папка для сохранения:`, `Не выбрана (по умолчанию: Загрузки/Wallhaven)`, `Меню`, `Настройки`, `О программе`, `Обновить`, `Только скачанные обои`, `Найти`, `Очистить`, `Поиск обоев (например, cyberpunk)…`, `Нет результатов`, `Ничего не найдено`, `Ошибка загрузки: проверьте подключение к интернету`, `Для Sketchy-контента нужен API-ключ (Настройки)`, `Для NSFW-контента нужен API-ключ (Настройки)`, `Сохранить`, `Установить обои`, `Открыть на сайте`, `Закрыть`, `Скачано:`, `Ошибка сохранения:`, `Не удалось загрузить изображение`, `Нет превью`, `Установлено успешно`, `Не удалось установить обои: нет портала или поддерживаемого окружения`, `Ошибка установки обоев: `, `Нет локального файла — сначала сохраните обои`, `Просмотр и скачивание обоев с wallhaven.cc`, `Версия 5.0.0`, `© 2026 Wallhaven Viewer`, `Ошибка создания папки кэша: `, `Ошибка создания папки метаданных: `, `Для Sketchy…`, `Для NSFW…`, sort `Relevance/Random/Date Added/Views/Favorites/Toplist/Hot`, `Любое`, categories `General/Anime/People`, purity `SFW/Sketchy/NSFW`, resolutions `XGA/HD/FHD/QHD/4K/5K/8K`, ratios `16:9/16:10/4:3/5:4/21:9/32:9`, `sorting` `relevance/random/date_added/views/favorites/toplist/hot`. 

--------------------------------------------------------------------------------
## 14. Provenance / evidence

Craft Anything v0.6.1 Deep mode; `core_target_open`; `native_strings_find` (`.` regex; `mode literal|regex`; `case_sensitive=false`; `limit/offset`; `total=2014`, `strings_with_references=929`, `referencing_function_count=100`); `native_strings_browse`; `native_function_references_list` incoming+outgoing; `native_function_find`; `native_function_callers_list`; `native_function_callees_list`; `native_call_path_find`; `native_function_pseudocode` (104/104 awaited, 0 failed); `native_functions_list` (961); `core_packed_files_list`/`core_packed_files_unpack` (`format=pyinstaller`, 3382 members, `contains`, offsets); `formats_bytecode_show`; `core_session_show`; `core_investigation_show`. Original `wallhaven_viewer` (`core/api.py`, `core/config.py`, `core/models.py`, `core/cache.py`, `core/wallpaper_setter.py`, `ui_qt/backend.py`, `ui_qt/app.py`, `ui_qt/qml/*`, `ui_gtk/*`, `__main__.py`) read from extracted bytecode; `wallhaven-viewer-win.spec`. Original source repo (per brief) `https://github.com/De1tago/wallhaven_viewer`. Existing `app/mechanics.json` (85 values) corroborates. Unknowns marked `unknown`/`estimated`. No network calls to wallhaven.cc were made in this session; no code/assets copied; nothing in the original executed.
