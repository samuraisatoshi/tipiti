.PHONY: pdf arxiv clean

MAIN := main
BUNDLE := tipiti-arxiv-submission.tar.gz
TECTONIC ?= $(shell command -v tectonic 2>/dev/null || echo $(HOME)/.local/bin/tectonic)

pdf:
	$(TECTONIC) -X compile $(MAIN).tex --keep-intermediates --keep-logs

arxiv: pdf
	@test -f $(MAIN).bbl || (echo "ERROR: $(MAIN).bbl missing" && exit 1)
	tar -czf $(BUNDLE) $(MAIN).tex $(MAIN).bbl references.bib
	@ls -lh $(BUNDLE)

clean:
	rm -f $(MAIN).aux $(MAIN).log $(MAIN).out $(MAIN).blg $(MAIN).toc $(MAIN).fls $(MAIN).fdb_latexmk $(MAIN).xdv
