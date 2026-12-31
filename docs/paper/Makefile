.PHONY: pdf arxiv clean

MAIN := main
BUNDLE := tipiti-arxiv-submission.tar.gz
ZENODO_PDF := tipiti-preprint-v1.11.0.pdf
ZENODO_BUNDLE := tipiti-preprint-v1.11.0-source.tar.gz
TECTONIC ?= $(shell command -v tectonic 2>/dev/null || echo $(HOME)/.local/bin/tectonic)

pdf:
	$(TECTONIC) -X compile $(MAIN).tex --keep-intermediates --keep-logs
	cp -f $(MAIN).pdf $(ZENODO_PDF)

arxiv: pdf
	@test -f $(MAIN).bbl || (echo "ERROR: $(MAIN).bbl missing" && exit 1)
	tar -czf $(BUNDLE) $(MAIN).tex $(MAIN).bbl references.bib
	cp -f $(BUNDLE) $(ZENODO_BUNDLE)
	@ls -lh $(BUNDLE) $(ZENODO_BUNDLE)

clean:
	rm -f $(MAIN).aux $(MAIN).log $(MAIN).out $(MAIN).blg $(MAIN).toc $(MAIN).fls $(MAIN).fdb_latexmk $(MAIN).xdv
