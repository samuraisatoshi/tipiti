@echo on
set ZSTD_LIB_DIR=%LIBRARY_LIB%

cargo-bundle-licenses --format yaml --output THIRDPARTY.yml
if errorlevel 1 exit 1

cargo install --no-track --locked --root "%PREFIX%" --path crates/tipiti-cli
if errorlevel 1 exit 1
