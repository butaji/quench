
            var source=new Intl.Locale('en');
            Object.setPrototypeOf(source,{marker:'source prototype'});
            var maximum=Intl.Locale.prototype.maximize.call(source);
            var minimum=Intl.Locale.prototype.minimize.call(source);
            print(Object.getPrototypeOf(maximum)===Intl.Locale.prototype);
            print(Object.getPrototypeOf(minimum)===Intl.Locale.prototype);
            print(maximum.toString());print(minimum.toString());
            class CustomLocale extends Intl.Locale {}
            var custom=new CustomLocale('en');
            print(Object.getPrototypeOf(custom.maximize())===Intl.Locale.prototype);
            print(Object.getPrototypeOf(custom.minimize())===Intl.Locale.prototype);
            var foreign=$262.createRealm().global;
            print(Object.getPrototypeOf(foreign.Intl.Locale.prototype.maximize.call(source))===foreign.Intl.Locale.prototype);
            print(Object.getPrototypeOf(foreign.Intl.Locale.prototype.minimize.call(source))===foreign.Intl.Locale.prototype);
            print(Object.getPrototypeOf(Intl.Locale.prototype.maximize.call(new foreign.Intl.Locale('en')))===Intl.Locale.prototype);
            
// expect: true
// expect: true
// expect: en-Latn-US
// expect: en
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
