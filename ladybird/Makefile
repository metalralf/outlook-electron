# Builds appmode.so against the Qt 6 headers on this system; see appmode.cpp for why it
# doesn't link to Qt.
QT_INCLUDE ?= $(shell pkg-config --variable=includedir Qt6Widgets 2>/dev/null || echo /usr/include/qt6)

appmode.so: appmode.cpp
	$(CXX) -std=c++17 -O2 -fPIC -shared $(CXXFLAGS) \
		-I$(QT_INCLUDE) -I$(QT_INCLUDE)/QtCore -I$(QT_INCLUDE)/QtGui -I$(QT_INCLUDE)/QtWidgets \
		-o $@ $< -Wl,-z,lazy -Wl,--as-needed

clean:
	rm -f appmode.so
